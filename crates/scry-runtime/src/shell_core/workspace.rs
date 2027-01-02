use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

use scry_core::{
    ContainerViewMode, CustomColors, ExternalOpenRequest, FeedItem, MIN_SETTINGS_WINDOW_HEIGHT,
    MIN_SETTINGS_WINDOW_WIDTH, NavAction, ShellTabKind, TabId, TabModifyOp, TabTree,
    WindowGeometry, WorkspaceEffects, sort_feed_items_chronologically,
};

use crate::chrome_models::{
    BlankTabViewModel, ContainerSurfaceViewModel, DormantPluginViewModel,
    FolderOverviewChildModel, SidebarContextMenuModel, SidebarViewModel, UnclaimedUrlViewModel,
    project_blank_tab_model, project_closed_history, project_container_mode_bar,
    project_dormant_plugin_model, project_folder_overview_rows, project_sidebar_header_buttons,
    project_sidebar_rows, project_tab_context_menu, project_unclaimed_url_model,
};
use crate::plugin::{
    CrossUrlMode, CrossUrlRequest, PluginEvent, ScrollAlignMode, ScrollOp, ScrollSlot,
};
use crate::route::{PluginRoute, SYSTEM_PLUGIN_ID};
use crate::router::RuntimeRouter;
use crate::workspace::{RuntimeWindowId, ShellWorkspace};

use super::{
    ActiveSurface, HostEffects, PanelFrame, RuntimeWindowChrome, SettingsWindowFrame, ShellCore,
    ShellFocusRequest, ShellFrame, ViewLifecycleStep, WindowFrame,
};

/// Resolves the effective target browser window for window-scoped commands and actions,
/// preferring `current_window` when still open in `workspace` and falling back to
/// `workspace.focused_id()`.
pub fn resolve_target_window(
    workspace: &ShellWorkspace,
    current_window: Option<RuntimeWindowId>,
) -> Option<RuntimeWindowId> {
    current_window
        .filter(|w| workspace.contains_window(*w))
        .or_else(|| workspace.focused_id())
}

/// Resolves the effective [`ContainerViewMode`] for a `Container` folder tab from its configured
/// mode, homogeneous custom-merge support, and whether any descendant projects `FeedItem`s.
pub fn resolve_container_view_mode(
    configured: ContainerViewMode,
    can_custom_merge: bool,
    has_any_feed_items: bool,
) -> ContainerViewMode {
    match configured {
        ContainerViewMode::Auto => {
            if can_custom_merge {
                ContainerViewMode::PluginMerged
            } else if has_any_feed_items {
                ContainerViewMode::UnifiedFeed
            } else {
                ContainerViewMode::FolderOverview
            }
        }
        ContainerViewMode::PluginMerged => {
            if can_custom_merge {
                ContainerViewMode::PluginMerged
            } else if has_any_feed_items {
                ContainerViewMode::UnifiedFeed
            } else {
                ContainerViewMode::FolderOverview
            }
        }
        ContainerViewMode::UnifiedFeed => ContainerViewMode::UnifiedFeed,
        ContainerViewMode::FolderOverview => ContainerViewMode::FolderOverview,
    }
}

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + crate::settings_controller::SettingsPluginHost,
{
    pub fn homogeneous_container_plugin<'a>(
        &self,
        tab_tree: &'a TabTree<PluginRoute>,
        container_id: TabId,
    ) -> Option<(&'static str, Vec<(TabId, &'a PluginRoute)>)> {
        let custom = &self.custom_container_plugins;
        self.router.as_ref().homogeneous_container_plugin_with_filter(
            tab_tree,
            container_id,
            &self.settings,
            self.settings.profile().is_standalone,
            |pid| custom.as_ref().is_none_or(|s| s.contains(pid)),
        )
    }

    /// Resolves the effective [`ContainerViewMode`] for `container_id` inside `tab_tree`,
    /// returning `None` if `container_id` does not exist or is not a `Container` tab.
    pub fn resolved_container_view_mode(
        &self,
        tab_tree: &TabTree<PluginRoute>,
        container_id: TabId,
    ) -> Option<ContainerViewMode> {
        let node = tab_tree.nodes.get(&container_id)?;
        if !node.is_container() {
            return None;
        }
        let can_plugin_merge = self
            .homogeneous_container_plugin(tab_tree, container_id)
            .is_some();
        let explicit_mode = tab_tree.container_view_mode(container_id);
        let has_feed_items = match explicit_mode {
            ContainerViewMode::UnifiedFeed | ContainerViewMode::FolderOverview => false,
            ContainerViewMode::PluginMerged | ContainerViewMode::Auto if can_plugin_merge => false,
            _ => self.router.as_ref().has_any_feed_items(
                &self.workspace,
                tab_tree,
                container_id,
                &self.media,
                &self.settings,
                self.settings.profile().is_standalone,
            ),
        };
        Some(resolve_container_view_mode(
            explicit_mode,
            can_plugin_merge,
            has_feed_items,
        ))
    }

    /// Resolves the active non-system plugin ID for `tab_tree`, honoring enabled state and
    /// effective [`ContainerViewMode::PluginMerged`] resolution for homogeneous `Container` tabs.
    pub fn active_plugin_for_tree<'a>(
        &self,
        tab_tree: &'a TabTree<PluginRoute>,
    ) -> Option<&'a str> {
        let is_standalone = self.settings.profile().is_standalone;
        let act = tab_tree.get_active_tab()?;
        match &act.kind {
            ShellTabKind::View(r) => {
                if r.plugin_id == SYSTEM_PLUGIN_ID {
                    return None;
                }
                self.router
                    .as_ref()
                    .is_plugin_enabled(&r.plugin_id, &self.settings, is_standalone)
                    .then_some(r.plugin_id.as_str())
            }
            ShellTabKind::Container => {
                if self.resolved_container_view_mode(tab_tree, act.id)
                    == Some(ContainerViewMode::PluginMerged)
                {
                    self.homogeneous_container_plugin(tab_tree, act.id)
                        .map(|(pid, _)| pid)
                } else {
                    None
                }
            }
            ShellTabKind::Blank => None,
        }
    }

    /// Resolves the active non-system plugin ID for browser window `wid`.
    pub fn active_plugin_for_window(&self, wid: RuntimeWindowId) -> Option<&str> {
        self.workspace
            .window(wid)
            .and_then(|w| self.active_plugin_for_tree(w.tab_tree()))
    }

    /// Resolves the effective content-area [`CustomColors`] for `tab_tree`, applying any
    /// per-plugin [`scry_core::PluginThemeOverride`] when an active plugin is resolved.
    pub fn content_colors_for_tree(&self, tab_tree: &TabTree<PluginRoute>) -> CustomColors {
        let pid = self.active_plugin_for_tree(tab_tree);
        self.settings.content_colors(pid).clone()
    }

    /// Resolves the effective content-area [`CustomColors`] for browser window `wid`.
    pub fn content_colors_for_window(&self, wid: RuntimeWindowId) -> CustomColors {
        let pid = self.active_plugin_for_window(wid);
        self.settings.content_colors(pid).clone()
    }

    /// Resolves the effective sidebar [`CustomColors`] for `tab_tree`, respecting
    /// `keep_sidebar_global_theme`.
    pub fn sidebar_colors_for_tree(&self, tab_tree: &TabTree<PluginRoute>) -> CustomColors {
        let pid = self.active_plugin_for_tree(tab_tree);
        self.settings.sidebar_colors(pid).clone()
    }

    /// Resolves the effective sidebar [`CustomColors`] for browser window `wid`, respecting
    /// `keep_sidebar_global_theme`.
    pub fn sidebar_colors_for_window(&self, wid: RuntimeWindowId) -> CustomColors {
        let pid = self.active_plugin_for_window(wid);
        self.settings.sidebar_colors(pid).clone()
    }

    /// Formats the OS window title for browser window `wid`, falling back to the focused window
    /// or the profile's `app_name` when `wid` is not present.
    pub fn window_title(&self, wid: RuntimeWindowId) -> String {
        let app_name = &self.settings.profile().app_name;
        self.workspace
            .window(wid)
            .or_else(|| self.workspace.focused_window())
            .map(|win| win.window_title(app_name))
            .unwrap_or_else(|| app_name.clone())
    }

    /// Projects the toolkit-free [`SidebarViewModel`] for browser window `wid`.
    pub fn sidebar_view_model(&self, wid: RuntimeWindowId) -> Option<SidebarViewModel> {
        let win = self.workspace.window(wid)?;
        let tree = win.tab_tree();
        let active_id = tree.active_tab_id;
        let can_go_back = active_id.is_some_and(|tid| tree.can_go_back(tid));
        let can_go_forward = active_id.is_some_and(|tid| tree.can_go_forward(tid));
        let active_route = active_id
            .and_then(|tid| tree.nodes.get(&tid))
            .and_then(|n| n.kind.as_view());
        let is_standalone = self.settings.profile().is_standalone;
        let plugin_actions = self.router.as_ref().sidebar_header_actions(
            active_route,
            &self.settings,
            is_standalone,
        );
        let chrome = self.window_chrome(wid);
        let is_settings_active = self.settings.is_window_open()
            || active_route.is_some_and(PluginRoute::is_settings);
        let mut header_buttons = project_sidebar_header_buttons(
            plugin_actions,
            chrome.is_history_open,
            is_settings_active,
        );
        let caps = self.active_tab_context_capabilities(wid);
        if caps.info_panel {
            let insert_pos = header_buttons.len().saturating_sub(1);
            header_buttons.insert(
                insert_pos,
                crate::chrome_models::SidebarHeaderButtonModel::ContextSidebarToggle {
                    is_active: self.is_context_sidebar_open(wid),
                },
            );
        }
        if caps.minimap_rail {
            let insert_pos = header_buttons.len().saturating_sub(1);
            header_buttons.insert(
                insert_pos,
                crate::chrome_models::SidebarHeaderButtonModel::MinimapToggle {
                    is_active: self.is_minimap_open(wid),
                },
            );
        }
        let closed_history = chrome
            .is_history_open
            .then(|| project_closed_history(self.workspace.closed_history(Some(wid))));
        let rows = project_sidebar_rows(tree);
        let context_menu = chrome.context_menu_tab.and_then(|tid| {
            project_tab_context_menu(tree, tid, self.capabilities.multi_window)
        });
        let shell_settings = self.settings.shell_settings();

        Some(SidebarViewModel {
            window_id: wid,
            is_private_window: tree.is_private_window,
            tabs_header_label: if tree.is_private_window {
                "TABS [PRIVATE]"
            } else {
                "TABS"
            },
            can_go_back,
            can_go_forward,
            url_input: chrome.sidebar_url_input.clone(),
            url_placeholder: self.settings.profile().url_placeholder.clone(),
            header_buttons,
            is_history_open: chrome.is_history_open,
            closed_history,
            rows,
            selected_tab_count: tree.selected_tab_count(),
            context_menu,
            renaming_tab: chrome.renaming_tab,
            renaming_title: chrome.renaming_title.clone(),
            ui_font_size: shell_settings.ui_font_size,
            tab_font_size: shell_settings.tab_font_size,
            tab_style: shell_settings.sidebar_tab_style,
            smooth_wheel_scrolling: shell_settings.smooth_wheel_scrolling,
        })
    }

    /// Projects right-click context-menu enablement for `tab_id` inside browser window `wid`.
    pub fn tab_context_menu_model(
        &self,
        wid: RuntimeWindowId,
        tab_id: TabId,
    ) -> Option<SidebarContextMenuModel> {
        let win = self.workspace.window(wid)?;
        project_tab_context_menu(win.tab_tree(), tab_id, self.capabilities.multi_window)
    }

    /// Projects the toolkit-free [`BlankTabViewModel`] for a public or `PrivateTab` blank surface.
    pub fn blank_tab_view_model(&self, is_private: bool) -> BlankTabViewModel {
        project_blank_tab_model(is_private, &self.settings.profile().url_placeholder)
    }

    /// Projects the toolkit-free [`DormantPluginViewModel`] for a disabled plugin's preserved tab.
    pub fn dormant_plugin_view_model(
        &self,
        plugin_id: &str,
        tab_title: &str,
    ) -> DormantPluginViewModel {
        let plugin_name = self
            .router
            .as_ref()
            .plugin_name(plugin_id)
            .unwrap_or(plugin_id);
        project_dormant_plugin_model(plugin_id, plugin_name, tab_title)
    }

    /// Projects the toolkit-free [`UnclaimedUrlViewModel`] for an unclaimed external link tab.
    pub fn unclaimed_url_view_model(&self, url: &str) -> UnclaimedUrlViewModel {
        let has_explicit_fallback = self
            .settings
            .fallback_browser_command
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty());
        project_unclaimed_url_model(
            url,
            has_explicit_fallback,
            self.settings.profile().is_standalone,
        )
    }

    /// Projects the toolkit-free [`ContainerSurfaceViewModel`] (lazy feed probing, mode-bar buttons,
    /// `unprojected_note`, and sorted `UnifiedFeed` items when active) for `container_id` in `wid`.
    pub fn container_surface_view_model(
        &self,
        wid: RuntimeWindowId,
        container_id: TabId,
    ) -> Option<ContainerSurfaceViewModel> {
        let win = self.workspace.window(wid)?;
        let tree = win.tab_tree();
        let node = tree.nodes.get(&container_id)?;
        let configured_mode = node.container_view_mode;
        let folder_title = node.title.clone();
        let is_private = tree.is_private_window || node.is_private;
        let is_standalone = self.settings.profile().is_standalone;
        let newest_first = self.settings.unified_feed_newest_first;
        let media_only = self.settings.unified_feed_media_only;
        let (card_width_mode, max_card_width) =
            self.effective_unified_feed_card_width_for_tree(tree, container_id);
        let mut all_descendants = Vec::new();
        crate::router::collect_view_descendants(tree, container_id, &mut all_descendants);
        let child_tab_count = all_descendants.len();

        let merge_plugin_id = self
            .homogeneous_container_plugin(tree, container_id)
            .map(|(pid, _)| pid);
        let can_plugin_merge = merge_plugin_id.is_some();
        let needs_eager_feed = matches!(configured_mode, ContainerViewMode::UnifiedFeed)
            || (!can_plugin_merge
                && matches!(
                    configured_mode,
                    ContainerViewMode::Auto | ContainerViewMode::PluginMerged
                ));

        let (mut feed_items, mut unprojected_count, has_feed_items) = if needs_eager_feed {
            let (items, unproj) = self.router.as_ref().collect_feed_items(
                &self.workspace,
                tree,
                container_id,
                &self.media,
                &self.settings,
                is_standalone,
            );
            let non_empty = !items.is_empty();
            (items, unproj, non_empty)
        } else {
            let any = self.router.as_ref().has_any_feed_items(
                &self.workspace,
                tree,
                container_id,
                &self.media,
                &self.settings,
                is_standalone,
            );
            (Vec::new(), 0, any)
        };

        let mut mode_bar = project_container_mode_bar(
            container_id,
            configured_mode,
            can_plugin_merge,
            has_feed_items,
            unprojected_count,
        );
        if mode_bar.resolved_mode == ContainerViewMode::UnifiedFeed
            && feed_items.is_empty()
            && has_feed_items
        {
            let (items, unproj) = self.router.as_ref().collect_feed_items(
                &self.workspace,
                tree,
                container_id,
                &self.media,
                &self.settings,
                is_standalone,
            );
            feed_items = items;
            unprojected_count = unproj;
            mode_bar = project_container_mode_bar(
                container_id,
                configured_mode,
                can_plugin_merge,
                has_feed_items,
                unprojected_count,
            );
        }
        let filter_query = self.unified_feed_filter_query(container_id).to_string();
        let mut collapsed_stub_reasons = HashMap::new();
        let (selected_count, selected_only) = self
            .unified_feeds
            .get(container_id)
            .map(|uf| (uf.selected_count(), uf.is_selected_only()))
            .unwrap_or((0, false));
        if mode_bar.resolved_mode == ContainerViewMode::UnifiedFeed {
            collapsed_stub_reasons =
                self.apply_unified_feed_filters_and_stubs(&mut feed_items, container_id);
            if media_only {
                feed_items.retain(FeedItem::has_media);
                collapsed_stub_reasons
                    .retain(|k, _| feed_items.iter().any(|it| it.stable_u64_key() == *k));
            }
            if selected_only
                && let Some(uf) = self.unified_feeds.get(container_id)
            {
                feed_items.retain(|it| uf.is_card_selected(it.stable_u64_key()));
                collapsed_stub_reasons.retain(|k, _| uf.is_card_selected(*k));
            }
            if !feed_items.is_empty() {
                sort_feed_items_chronologically(&mut feed_items, newest_first);
            }
        }

        Some(ContainerSurfaceViewModel {
            container_id,
            folder_title,
            is_private,
            mode_bar,
            merge_plugin_id,
            feed_items,
            collapsed_stub_reasons,
            filter_query,
            newest_first,
            media_only,
            selected_count,
            selected_only,
            card_width_mode,
            max_card_width,
            child_tab_count,
        })
    }

    /// Projects recursive descendant rows for a `Container`'s `FolderOverview` surface.
    pub fn folder_overview_rows(
        &self,
        wid: RuntimeWindowId,
        container_id: TabId,
    ) -> Vec<FolderOverviewChildModel> {
        let Some(win) = self.workspace.window(wid) else {
            return Vec::new();
        };
        project_folder_overview_rows(win.tab_tree(), container_id)
    }

    pub fn commit_workspace(
        &mut self,
        ws_fx: WorkspaceEffects<RuntimeWindowId, PluginRoute>,
    ) -> HostEffects {
        let mut fx = self.commit_workspace_effects(ws_fx);
        if self.settle_capture {
            self.buffer_settle_effects(&mut fx);
        }
        fx
    }

    /// Projects the current per-frame read-only shell view model across all open browser windows,
    /// `SettingsWindow`, and `DockablePanel`s.
    pub fn frame(&self) -> ShellFrame<'_> {
        let focused_id = self.workspace.focused_id();
        let is_standalone = self.settings.profile().is_standalone;
        let app_name = &self.settings.profile().app_name;

        let mut windows = Vec::with_capacity(self.workspace.len());
        for &wid in self.workspace.window_ids() {
            let Some(win) = self.workspace.window(wid) else {
                continue;
            };
            let tree = win.tab_tree();
            let active_id = win.active_tab_id();
            let active_pid = self.active_plugin_for_tree(tree);
            let content_colors = self.settings.content_colors(active_pid).clone();
            let sidebar_colors = self.settings.sidebar_colors(active_pid).clone();
            let can_go_back = active_id.is_some_and(|tid| tree.can_go_back(tid));
            let can_go_forward = active_id.is_some_and(|tid| tree.can_go_forward(tid));
            let chrome = self.chrome.get(&wid).unwrap_or(&self.empty_chrome);
            let sidebar_width = self
                .sidebar_widths
                .get(&wid)
                .copied()
                .unwrap_or(self.settings.sidebar_width);

            let active_route = win.active_tab().and_then(|n| n.kind.as_view());
            let header_actions = self.router.as_ref().sidebar_header_actions(
                active_route,
                &self.settings,
                is_standalone,
            );

            let active_surface = match win.active_tab() {
                None => ActiveSurface::Blank,
                Some(node) => match &node.kind {
                    ShellTabKind::Blank => ActiveSurface::Blank,
                    ShellTabKind::View(route) => {
                        if route.is_settings() {
                            ActiveSurface::SettingsTab {
                                tab_id: node.id,
                                section: route.settings_section().unwrap_or("appearance"),
                            }
                        } else if route.is_archive() {
                            ActiveSurface::ArchiveTab {
                                tab_id: node.id,
                                plugin_filter: route.archive_plugin_filter(),
                            }
                        } else if let Some(url) = route.unclaimed_url() {
                            ActiveSurface::UnclaimedUrl {
                                tab_id: node.id,
                                url,
                            }
                        } else if !self.router.as_ref().is_plugin_enabled(
                            &route.plugin_id,
                            &self.settings,
                            is_standalone,
                        ) {
                            ActiveSurface::DormantPlugin {
                                tab_id: node.id,
                                route,
                                plugin_name: self.router.as_ref().plugin_name(&route.plugin_id),
                            }
                        } else {
                            ActiveSurface::PluginTab {
                                tab_id: node.id,
                                route,
                                is_private: tree.is_private_window || node.is_private,
                            }
                        }
                    }
                    ShellTabKind::Container => {
                        let hom = self.homogeneous_container_plugin(tree, node.id);
                        let custom_plugin_id = hom.as_ref().map(|(pid, _)| *pid);
                        let can_plugin_merge = custom_plugin_id.is_some();
                        let descendants = hom
                            .map(|(_, desc)| desc)
                            .unwrap_or_else(|| {
                                let mut desc = Vec::new();
                                crate::router::collect_view_descendants(tree, node.id, &mut desc);
                                desc
                            });
                        let (mut feed_items, unprojected_tabs) =
                            self.router.as_ref().collect_feed_items(
                                &self.workspace,
                                tree,
                                node.id,
                                &self.media,
                                &self.settings,
                                is_standalone,
                            );
                        let has_feed_items = !feed_items.is_empty();
                        let resolved_mode = resolve_container_view_mode(
                            node.container_view_mode,
                            can_plugin_merge,
                            has_feed_items,
                        );
                        if resolved_mode == ContainerViewMode::UnifiedFeed {
                            if self.settings.unified_feed_media_only {
                                feed_items.retain(FeedItem::has_media);
                            }
                            if let Some(uf) = self.unified_feeds.get(node.id)
                                && uf.is_selected_only()
                            {
                                feed_items.retain(|it| uf.is_card_selected(it.stable_u64_key()));
                            }
                        }
                        if !feed_items.is_empty() {
                            sort_feed_items_chronologically(
                                &mut feed_items,
                                self.settings.unified_feed_newest_first,
                            );
                        }
                        ActiveSurface::Container {
                            container_id: node.id,
                            title: &node.title,
                            is_private: tree.is_private_window || node.is_private,
                            configured_mode: node.container_view_mode,
                            resolved_mode,
                            custom_plugin_id,
                            descendants,
                            feed_items,
                            unprojected_tabs,
                        }
                    }
                },
            };

            let is_focused = focused_id == Some(wid);
            let mut docked_panels: Vec<PanelFrame<'_>> = self
                .dockable_panels
                .iter()
                .filter_map(|(id, st)| {
                    if !st.is_open || (st.is_detached && self.can_detach_panels()) {
                        return None;
                    }
                    let visible_here = if let Some(tid) = id.tab_id {
                        active_id == Some(tid)
                    } else if let Some(ptid) = st.pinned_tab_id {
                        tree.nodes.contains_key(&ptid)
                    } else {
                        is_focused
                    };
                    if !visible_here {
                        return None;
                    }
                    let target_tab = id.tab_id.or(st.pinned_tab_id).or(active_id);
                    self.router
                        .as_ref()
                        .is_plugin_panel_active(
                            &self.workspace,
                            &id.plugin_id,
                            &id.panel_key,
                            target_tab,
                            &self.media,
                            &self.settings,
                            is_standalone,
                        )
                        .then_some(PanelFrame {
                            id,
                            state: st,
                            target_tab,
                        })
                })
                .collect();
            docked_panels.sort_by(|a, b| {
                (&a.id.plugin_id, &a.id.panel_key, a.id.tab_id).cmp(&(
                    &b.id.plugin_id,
                    &b.id.panel_key,
                    b.id.tab_id,
                ))
            });

            let search = active_id.and_then(|tid| self.search_states.get(&tid));

            windows.push(WindowFrame {
                id: wid,
                title: win.window_title(app_name),
                is_focused,
                is_private_window: win.is_private_window(),
                geometry: win.geometry,
                sidebar_width,
                can_go_back,
                can_go_forward,
                chrome,
                content_colors,
                sidebar_colors,
                active_surface,
                docked_panels,
                search,
                header_actions,
            });
        }

        let settings_window = if self.can_open_settings_window() && self.settings.is_window_open() {
            Some(SettingsWindowFrame {
                section: self.settings.window_section(),
                width: self
                    .settings
                    .settings_window_width
                    .max(MIN_SETTINGS_WINDOW_WIDTH),
                height: self
                    .settings
                    .settings_window_height
                    .max(MIN_SETTINGS_WINDOW_HEIGHT),
                colors: self.settings.global_colors().clone(),
                status: self.settings.status(),
                pending_reset: self.settings.pending_reset(),
            })
        } else {
            None
        };

        let mut detached_panels: Vec<PanelFrame<'_>> = if self.can_detach_panels() {
            let fallback_active = self
                .workspace
                .focused_window()
                .and_then(|w| w.active_tab_id());
            self.dockable_panels
                .iter()
                .filter_map(|(id, st)| {
                    if !st.is_open || !st.is_detached {
                        return None;
                    }
                    let target_tab = id.tab_id.or(st.pinned_tab_id).or(fallback_active);
                    self.router
                        .as_ref()
                        .is_plugin_panel_active(
                            &self.workspace,
                            &id.plugin_id,
                            &id.panel_key,
                            target_tab,
                            &self.media,
                            &self.settings,
                            is_standalone,
                        )
                        .then_some(PanelFrame {
                            id,
                            state: st,
                            target_tab,
                        })
                })
                .collect()
        } else {
            Vec::new()
        };
        detached_panels.sort_by(|a, b| {
            (&a.id.plugin_id, &a.id.panel_key, a.id.tab_id).cmp(&(
                &b.id.plugin_id,
                &b.id.panel_key,
                b.id.tab_id,
            ))
        });

        ShellFrame {
            focused_window_id: focused_id,
            windows,
            settings_window,
            detached_panels,
            global_colors: self.settings.global_colors().clone(),
            ui_scale: self.settings.ui_scale,
        }
    }

    pub(super) fn default_window_geometry(&self) -> WindowGeometry {
        WindowGeometry {
            width: self.settings.window_width.max(480.0),
            height: self.settings.window_height.max(360.0),
            sidebar_visible: true,
        }
    }

    pub(super) fn open_settings_internal(&mut self, section: Option<&str>) -> HostEffects {
        if !self.can_open_settings_window() {
            return self.open_settings_tab_internal(None, section);
        }
        self.settings.mark_window_open(section);
        let mut fx = HostEffects::none();
        fx.open_settings_window = Some(self.settings.window_section().to_string());
        fx
    }

    pub(super) fn open_settings_tab_internal(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        section: Option<&str>,
    ) -> HostEffects {
        let Some(wid) = resolve_target_window(&self.workspace, window_id) else {
            return HostEffects::none();
        };
        let active_id = self.workspace.window(wid).and_then(|w| w.active_tab_id());
        let target_route = PluginRoute::settings(section);
        let ws_fx = self.exec_nav_in_window(
            wid,
            active_id,
            NavAction::FocusOrOpen {
                route: target_route,
                title: "Settings".to_string(),
                focus: true,
            },
        );
        self.commit_workspace_effects(ws_fx)
    }

    pub(super) fn should_update_matched_in_place(nav: &NavAction<PluginRoute>) -> bool {
        matches!(
            nav,
            NavAction::FocusOrOpen { route, .. }
                if (route.is_settings() && route.settings_section().is_some())
                    || route.is_archive()
        )
    }

    pub(super) fn with_nav_focus(nav: NavAction<PluginRoute>, focus: bool) -> NavAction<PluginRoute> {
        match nav {
            NavAction::FocusOrOpen { route, title, .. } => {
                NavAction::FocusOrOpen { route, title, focus }
            }
            NavAction::OpenNew { route, title }
            | NavAction::ReplaceActive { route, title }
            | NavAction::OpenBackground { route, title } => {
                if focus {
                    NavAction::FocusOrOpen {
                        route,
                        title,
                        focus: true,
                    }
                } else {
                    NavAction::OpenBackground { route, title }
                }
            }
        }
    }

    pub(super) fn exec_nav_in_window(
        &mut self,
        wid: RuntimeWindowId,
        source_tab: Option<TabId>,
        nav: NavAction<PluginRoute>,
    ) -> WorkspaceEffects<RuntimeWindowId, PluginRoute> {
        let replace_prev = if matches!(nav, NavAction::ReplaceActive { .. }) {
            let tid =
                source_tab.or_else(|| self.workspace.window(wid).and_then(|w| w.active_tab_id()));
            tid.and_then(|id| self.capture_tab_kind_and_scroll(id).map(|p| (id, p)))
        } else {
            None
        };
        let update_matched = Self::should_update_matched_in_place(&nav);
        let router_ref = self.router.as_ref();
        let fx = self.workspace.navigate_in_window(
            wid,
            source_tab,
            nav,
            |a, b| router_ref.routes_match(a, b),
            update_matched,
        );
        if let Some((tid, prev)) = replace_prev
            && fx.affected_tab == Some(tid)
        {
            self.stamp_back_history_scroll_if_kind_changed(wid, tid, Some(prev));
        }
        fx
    }

    pub(super) fn exec_nav_workspace(
        &mut self,
        nav: NavAction<PluginRoute>,
        is_private: bool,
    ) -> WorkspaceEffects<RuntimeWindowId, PluginRoute> {
        if !self.capabilities.multi_window
            && let Some(wid) = self.workspace.focused_id()
        {
            let replace_prev = if matches!(nav, NavAction::ReplaceActive { .. }) {
                self.workspace
                    .window(wid)
                    .and_then(|w| w.active_tab_id())
                    .and_then(|id| self.capture_tab_kind_and_scroll(id).map(|p| (id, p)))
            } else {
                None
            };
            let update_matched = Self::should_update_matched_in_place(&nav);
            let router_ref = self.router.as_ref();
            let fx = self.workspace.navigate_in_window_with_privacy(
                wid,
                None,
                is_private,
                nav,
                |a, b| router_ref.routes_match(a, b),
                update_matched,
            );
            if let Some((tid, prev)) = replace_prev
                && fx.affected_tab == Some(tid)
            {
                self.stamp_back_history_scroll_if_kind_changed(wid, tid, Some(prev));
            }
            return fx;
        }
        let update_matched = Self::should_update_matched_in_place(&nav);
        let default_geom = self.default_window_geometry();
        let router_ref = self.router.as_ref();
        self.workspace.navigate_workspace(
            nav,
            is_private,
            default_geom,
            |a, b| router_ref.routes_match(a, b),
            update_matched,
            RuntimeWindowId::unique,
        )
    }

    pub(super) fn launch_or_record_external_url(&mut self, url: &str, fx: &mut HostEffects) {
        let Ok(validated) = scry_plugin_sdk::validate_external_http_url(url) else {
            return;
        };
        self.recorded_external_urls.push(validated.clone());
        fx.launched_external_urls.push(validated.clone());
        self.settings.launch_external_url(&validated);
    }

    fn is_allowed_cross_url(url: &str) -> bool {
        let trimmed = url.trim();
        if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
            return false;
        }
        if scry_plugin_sdk::validate_external_http_url(trimmed).is_ok() {
            return true;
        }
        let lower = trimmed.to_ascii_lowercase();
        // Reject dangerous non-HTTP URI schemes and internal shell system routes (other than archive).
        if lower.starts_with("file:")
            || lower.starts_with("javascript:")
            || lower.starts_with("data:")
            || lower.starts_with("vbscript:")
            || lower.starts_with("smb:")
            || lower.starts_with("ms-msdt:")
            || lower.starts_with("about:")
            || lower.starts_with("blob:")
        {
            return false;
        }
        if lower.starts_with("scry://") {
            return lower == "scry://archive"
                || lower.starts_with("scry://archive/")
                || lower.starts_with("scry://archive?");
        }
        if let Some(rest) = trimmed
            .strip_prefix("forum:")
            .or_else(|| trimmed.strip_prefix("FORUM:"))
        {
            return scry_plugin_sdk::validate_external_http_url(rest).is_ok();
        }
        // Allow registered plugin custom URI schemes (e.g., `notes://`, `note:`, or third-party
        // plugin schemes) only for in-app plugin routing — unclaimed non-HTTP URLs are still
        // blocked by `validate_external_http_url` before any OS external launcher runs.
        trimmed.contains("://") || lower.starts_with("note:")
    }

    pub(super) fn resolve_url_to_nav(
        &mut self,
        raw_url: &str,
        active_route: Option<&PluginRoute>,
        is_private: bool,
        allow_os_default_fallback: bool,
        fx: &mut HostEffects,
    ) -> Option<NavAction<PluginRoute>> {
        self.resolve_url_to_nav_with_options(
            raw_url,
            active_route,
            is_private,
            allow_os_default_fallback,
            true,
            fx,
        )
    }

    fn resolve_url_to_nav_with_options(
        &mut self,
        raw_url: &str,
        active_route: Option<&PluginRoute>,
        is_private: bool,
        allow_os_default_fallback: bool,
        expand_short_protocols: bool,
        fx: &mut HostEffects,
    ) -> Option<NavAction<PluginRoute>> {
        let trimmed = raw_url.trim();
        if trimmed.is_empty() {
            return None;
        }
        let expanded = if expand_short_protocols {
            self.settings.expand_short_protocol(trimmed)
        } else {
            None
        };
        let effective = expanded.as_deref().unwrap_or(trimmed);
        let is_standalone = self.settings.profile().is_standalone;
        if let Some((parsed_nav, fetch_task)) = self.router.as_mut().parse_url(
            effective,
            active_route,
            is_private,
            &self.settings,
            is_standalone,
        ) {
            fx.plugin_tasks.extend(fetch_task);
            return Some(parsed_nav);
        }

        let has_explicit_fallback = self
            .settings
            .fallback_browser_command
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty());
        if allow_os_default_fallback || has_explicit_fallback {
            self.launch_or_record_external_url(effective, fx);
            None
        } else {
            let unclaimed_route = PluginRoute::unclaimed(effective);
            let title = unclaimed_route.title.clone();
            Some(NavAction::FocusOrOpen {
                route: unclaimed_route,
                title,
                focus: true,
            })
        }
    }

    pub(super) fn submit_window_url_internal(&mut self, wid: RuntimeWindowId) -> HostEffects {
        let mut fx = HostEffects::none();
        let raw = self
            .chrome
            .get(&wid)
            .map(|c| c.sidebar_url_input.trim().to_string())
            .unwrap_or_default();
        if raw.is_empty() {
            fx.focus_requests.push(ShellFocusRequest::Unfocus);
            return fx;
        }
        let Some((parent_id, is_priv, active_route)) = self.workspace.window(wid).map(|win| {
            let (target_parent, priv_ctx) = win.tab_tree().url_bar_nav_target();
            let act_r = win.active_tab().and_then(|n| n.kind.as_view().cloned());
            (target_parent, priv_ctx, act_r)
        }) else {
            return fx;
        };
        let Some(nav) =
            self.resolve_url_to_nav(&raw, active_route.as_ref(), is_priv, true, &mut fx)
        else {
            fx.focus_requests.push(ShellFocusRequest::Unfocus);
            return fx;
        };
        self.chrome.entry(wid).or_default().sidebar_url_input.clear();
        let update_matched = Self::should_update_matched_in_place(&nav);
        let router_ref = self.router.as_ref();
        let ws_fx = self.workspace.navigate_in_window_with_privacy(
            wid,
            parent_id,
            is_priv,
            nav,
            |a, b| router_ref.routes_match(a, b),
            update_matched,
        );
        let had_activation = !ws_fx.activated_tabs.is_empty();
        fx.merge(self.commit_workspace_effects(ws_fx));
        if !had_activation && let Some(win) = self.workspace.window(wid) {
            self.chrome
                .entry(wid)
                .or_default()
                .sync_url_from_tree(win.tab_tree());
        }
        fx.focus_requests.push(ShellFocusRequest::Unfocus);
        fx
    }

    pub(super) fn handle_cross_url_internal(&mut self, req: CrossUrlRequest) -> HostEffects {
        let mut fx = HostEffects::none();
        let trimmed = req.url.trim();
        if trimmed.is_empty() {
            return fx;
        }
        if req.mode == CrossUrlMode::ForceExternal {
            self.launch_or_record_external_url(trimmed, &mut fx);
            return fx;
        }
        if !Self::is_allowed_cross_url(trimmed) {
            return fx;
        }
        let target_wid = req
            .source_tab
            .and_then(|tid| self.workspace.window_containing_tab(tid))
            .or_else(|| self.workspace.focused_id());
        let Some(wid) = target_wid else {
            return fx;
        };
        let force_priv = matches!(
            req.mode,
            CrossUrlMode::OpenPrivateChild | CrossUrlMode::OpenPrivateChildBackground
        );
        let Some((source_tab, is_priv, active_route)) = self.workspace.window(wid).map(|win| {
            let src = req.source_tab.or_else(|| win.active_tab_id());
            let priv_ctx = force_priv || win.tab_tree().is_private_context(src);
            let act_r = src
                .and_then(|tid| win.tab_tree().nodes.get(&tid))
                .and_then(|n| n.kind.as_view().cloned());
            (src, priv_ctx, act_r)
        }) else {
            return fx;
        };
        let Some(parsed_nav) = self.resolve_url_to_nav_with_options(
            trimmed,
            active_route.as_ref(),
            is_priv,
            true,
            false,
            &mut fx,
        ) else {
            return fx;
        };
        let (route, title) = match &parsed_nav {
            NavAction::OpenNew { route, title }
            | NavAction::OpenBackground { route, title }
            | NavAction::FocusOrOpen { route, title, .. }
            | NavAction::ReplaceActive { route, title } => (route.clone(), title.clone()),
        };
        let effective_nav = match req.mode {
            CrossUrlMode::OpenChildBackground | CrossUrlMode::OpenPrivateChildBackground => {
                NavAction::OpenBackground { route, title }
            }
            CrossUrlMode::OpenBackground => NavAction::FocusOrOpen {
                route,
                title,
                focus: false,
            },
            CrossUrlMode::ReplaceActive => NavAction::ReplaceActive { route, title },
            CrossUrlMode::OpenChild
            | CrossUrlMode::OpenPrivateChild
            | CrossUrlMode::ForceExternal => match parsed_nav {
                NavAction::FocusOrOpen { route, title, .. } => NavAction::FocusOrOpen {
                    route,
                    title,
                    focus: true,
                },
                other => other,
            },
        };
        let update_matched = Self::should_update_matched_in_place(&effective_nav);
        let router_ref = self.router.as_ref();
        let ws_fx = self.workspace.navigate_in_window_with_privacy(
            wid,
            source_tab,
            force_priv,
            effective_nav,
            |a, b| router_ref.routes_match(a, b),
            update_matched,
        );
        fx.merge(self.commit_workspace_effects(ws_fx));
        fx
    }

    /// Computes the host-OS `SystemTray` tooltip summary (e.g. `"scry"`, `"scry — 3 unread"`, or
    /// `"scry — 3 unread (1 (You))"`), strictly excluding all `PrivateTab`s and `PrivateWindow`s.
    pub fn tray_tooltip_summary(&self) -> String {
        let app_name = &self.settings.profile().app_name;
        let mut total_unread: usize = 0;
        let mut total_highlights: usize = 0;
        let mut highlight_label: Option<String> = None;

        for &wid in self.workspace.window_ids() {
            let Some(win) = self.workspace.window(wid) else {
                continue;
            };
            if win.is_private_window() {
                continue;
            }
            let tree = win.tab_tree();
            for tab_id in tree.all_tab_ids_dfs() {
                let Some(node) = tree.nodes.get(&tab_id) else {
                    continue;
                };
                if node.is_private || node.is_container() {
                    continue;
                }
                total_unread = total_unread.saturating_add(node.badge.primary_count);
                if node.badge.highlight_count > 0 {
                    total_highlights = total_highlights.saturating_add(node.badge.highlight_count);
                    if highlight_label.is_none()
                        && let Some(lbl) = node
                            .badge
                            .highlight_label
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                    {
                        highlight_label = Some(lbl.to_string());
                    }
                }
            }
        }

        if total_unread == 0 && total_highlights == 0 {
            return app_name.clone();
        }
        let lbl = highlight_label.as_deref().unwrap_or("highlight");
        if total_unread > 0 && total_highlights > 0 {
            format!("{app_name} — {total_unread} unread ({total_highlights} {lbl})")
        } else if total_unread > 0 {
            format!("{app_name} — {total_unread} unread")
        } else {
            format!("{app_name} — {total_highlights} {lbl}")
        }
    }

    pub(super) fn quit_application_internal(&mut self) -> HostEffects {
        self.os_focused_window = None;
        let mut fx = HostEffects::none();
        self.reset_tray_on_quit(&mut fx);

        // Persist non-private session state before tearing down private contexts.
        if let Some(json) = self.workspace.to_session_json() {
            self.settings.persist_session_json(&json);
            fx.session_saved = true;
        }

        // Purge all PrivateWindows and PrivateTabs and emit AllPrivateClosed / PurgeAllPrivate.
        let mut ws_fx = WorkspaceEffects::default();
        let private_windows: Vec<RuntimeWindowId> = self
            .workspace
            .window_ids()
            .iter()
            .copied()
            .filter(|&wid| {
                self.workspace
                    .window(wid)
                    .is_some_and(|w| w.is_private_window())
            })
            .collect();
        for wid in private_windows {
            ws_fx.merge(self.workspace.close_window(wid));
        }

        let mut private_tabs: Vec<TabId> = Vec::new();
        for &wid in self.workspace.window_ids() {
            if let Some(win) = self.workspace.window(wid)
                && !win.is_private_window()
            {
                for (&tid, node) in &win.tab_tree().nodes {
                    if node.is_private {
                        private_tabs.push(tid);
                    }
                }
            }
        }
        if !private_tabs.is_empty() {
            ws_fx.merge(self.workspace.close_tabs(&private_tabs));
        }
        // Always ensure private overlays/media/state are purged on explicit application quit.
        ws_fx.all_private_closed = true;
        fx.merge(self.commit_workspace_effects(ws_fx));
        fx.quit_application = true;
        fx
    }

    pub(super) fn handle_external_open_internal(&mut self, req: ExternalOpenRequest) -> HostEffects {
        let mut fx = HostEffects::none();
        let mut ws_fx = WorkspaceEffects::default();
        let geom = self.default_window_geometry();
        let focus = !req.background;
        let should_restore_tray = self.tray.hidden && !req.start_minimized && !req.background;
        if should_restore_tray {
            fx.merge(self.restore_from_tray_internal());
        }

        if self.capabilities.multi_window && (req.private_window || req.new_window) {
            let mut tree = if req.private_window {
                TabTree::new_private_window()
            } else {
                TabTree::new()
            };
            tree.bump_next_id(self.workspace.next_tab_id());
            if req.urls.is_empty() {
                if req.private_window || req.private_tab {
                    tree.add_private_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                } else {
                    tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                }
            }
            let new_wid = RuntimeWindowId::unique();
            ws_fx.merge(self.workspace.open_window(new_wid, tree, geom, true));
            let want_priv = req.private_window || req.private_tab;
            for raw_url in &req.urls {
                if let Some(parsed_nav) =
                    self.resolve_url_to_nav(raw_url, None, want_priv, false, &mut fx)
                {
                    let nav = Self::with_nav_focus(parsed_nav, focus);
                    ws_fx.merge(self.exec_nav_in_window(new_wid, None, nav));
                }
            }
            fx.merge(self.commit_workspace_effects(ws_fx));
            if should_restore_tray && fx.focused_window.is_none() {
                fx.focused_window = self
                    .workspace
                    .focused_id()
                    .or_else(|| self.workspace.window_ids().first().copied());
            }
            return fx;
        }

        let want_private = req.private_window || req.private_tab;
        if req.urls.is_empty() {
            if !want_private
                && self.capabilities.multi_window
                && self
                    .workspace
                    .focused_window()
                    .is_some_and(|w| w.is_private_window())
            {
                if let Some(reg_wid) = self.workspace.window_ids().iter().rev().copied().find(|&w| {
                    self.workspace
                        .window(w)
                        .is_some_and(|win| !win.is_private_window())
                }) {
                    ws_fx.merge(self.workspace.focus_window(reg_wid));
                } else {
                    let mut tree = TabTree::new();
                    tree.bump_next_id(self.workspace.next_tab_id());
                    tree.add_tab(None, "New Tab".to_string(), ShellTabKind::Blank);
                    let new_wid = RuntimeWindowId::unique();
                    ws_fx.merge(self.workspace.open_window(new_wid, tree, geom, true));
                }
            } else if let Some(wid) = self.workspace.focused_id()
                && (want_private || req.new_window)
            {
                ws_fx.merge(self.workspace.modify_tab(
                    wid,
                    TabModifyOp::AddBlankTab {
                        parent_id: None,
                        force_private: want_private,
                        select: focus,
                    },
                ));
            }
            fx.merge(self.commit_workspace_effects(ws_fx));
            if should_restore_tray && fx.focused_window.is_none() {
                fx.focused_window = self
                    .workspace
                    .focused_id()
                    .or_else(|| self.workspace.window_ids().first().copied());
            }
            return fx;
        }

        for raw_url in &req.urls {
            if let Some(parsed_nav) =
                self.resolve_url_to_nav(raw_url, None, want_private, false, &mut fx)
            {
                let nav = Self::with_nav_focus(parsed_nav, focus);
                ws_fx.merge(self.exec_nav_workspace(nav, want_private));
            }
        }
        fx.merge(self.commit_workspace_effects(ws_fx));
        if should_restore_tray && fx.focused_window.is_none() {
            fx.focused_window = self
                .workspace
                .focused_id()
                .or_else(|| self.workspace.window_ids().first().copied());
        }
        if !req.start_minimized
            && !req.urls.is_empty()
            && let Some(target_wid) = fx
                .focused_window
                .or_else(|| self.workspace.focused_id())
                .or_else(|| self.workspace.window_ids().first().copied())
            && self.os_focused_window != Some(target_wid)
        {
            fx.request_user_attention = Some(target_wid);
        }
        fx
    }

    /// Handles a request/response [`crate::agent_bridge::IpcRpcRequest`] from `AgentBridge`
    /// over `scry`'s local `0600` Unix domain socket.
    ///
    /// **Privacy invariant:** Every `PrivateWindow` and `PrivateTab` is strictly invisible to
    /// `ListTabs` and `GetActiveTab`, and `OpenUrls` always targets a non-private window.
    pub fn handle_ipc_rpc(
        &mut self,
        req: crate::agent_bridge::IpcRpcRequest,
    ) -> (crate::agent_bridge::IpcRpcResponse, HostEffects) {
        use crate::agent_bridge::{AgentTabInfo, IpcRpcRequest, IpcRpcResponse};

        let snapshot_tab = |wid: RuntimeWindowId,
                            tab: &scry_core::TabNode<PluginRoute>,
                            active_id: Option<TabId>|
         -> Option<AgentTabInfo> {
            if tab.is_private {
                return None;
            }
            let (plugin_id, url, is_container) = match &tab.kind {
                ShellTabKind::View(route) => (
                    Some(route.plugin_id.clone()),
                    route.uri.clone(),
                    false,
                ),
                ShellTabKind::Container => (None, String::new(), true),
                ShellTabKind::Blank => (None, String::new(), false),
            };
            Some(AgentTabInfo {
                window_id: wid.as_u64(),
                tab_id: tab.id,
                parent_tab_id: tab.parent_id,
                plugin_id,
                url,
                title: tab.title.clone(),
                is_active: active_id == Some(tab.id),
                is_container,
            })
        };

        match req {
            IpcRpcRequest::ListTabs => {
                let mut tabs = Vec::new();
                for &wid in self.workspace.window_ids() {
                    let Some(win) = self.workspace.window(wid) else {
                        continue;
                    };
                    if win.is_private_window() {
                        continue;
                    }
                    let tree = win.tab_tree();
                    let active_id = tree.active_tab_id;
                    // Walk all root nodes and their recursive children in tree order,
                    // strictly skipping any private tab or private subtree.
                    let mut stack: Vec<TabId> = tree.root_tabs.iter().rev().copied().collect();
                    while let Some(tid) = stack.pop() {
                        let Some(node) = tree.nodes.get(&tid) else {
                            continue;
                        };
                        if node.is_private {
                            continue;
                        }
                        if let Some(info) = snapshot_tab(wid, node, active_id) {
                            tabs.push(info);
                        }
                        for &cid in node.children.iter().rev() {
                            stack.push(cid);
                        }
                    }
                }
                (IpcRpcResponse::Tabs { tabs }, HostEffects::none())
            }
            IpcRpcRequest::GetActiveTab => {
                let active = self.workspace.focused_id().and_then(|wid| {
                    let win = self.workspace.window(wid)?;
                    if win.is_private_window() {
                        return None;
                    }
                    let tree = win.tab_tree();
                    let tid = tree.active_tab_id?;
                    let node = tree.nodes.get(&tid)?;
                    snapshot_tab(wid, node, Some(tid))
                });
                (
                    IpcRpcResponse::ActiveTab { tab: active },
                    HostEffects::none(),
                )
            }
            IpcRpcRequest::OpenUrls {
                urls,
                container_title,
                background,
            } => {
                let mut fx = HostEffects::none();
                let mut ws_fx = WorkspaceEffects::default();
                let focus = !background;
                if self.tray.hidden && focus {
                    fx.merge(self.restore_from_tray_internal());
                }
                let target_wid = self
                    .workspace
                    .focused_id()
                    .filter(|&w| {
                        self.workspace
                            .window(w)
                            .is_some_and(|win| !win.is_private_window())
                    })
                    .or_else(|| {
                        self.workspace
                            .window_ids()
                            .iter()
                            .rev()
                            .copied()
                            .find(|&w| {
                                self.workspace
                                    .window(w)
                                    .is_some_and(|win| !win.is_private_window())
                            })
                    })
                    .unwrap_or_else(|| {
                        let mut tree = TabTree::new();
                        tree.bump_next_id(self.workspace.next_tab_id());
                        let new_wid = RuntimeWindowId::unique();
                        let geom = self.default_window_geometry();
                        ws_fx.merge(self.workspace.open_window(new_wid, tree, geom, focus));
                        new_wid
                    });

                let parent_container = if let Some(ref title) = container_title {
                    let before_roots: Vec<TabId> = self
                        .workspace
                        .window(target_wid)
                        .map(|w| w.tab_tree().root_tabs.clone())
                        .unwrap_or_default();
                    let c_fx = self.workspace.modify_tab(
                        target_wid,
                        TabModifyOp::AddContainer {
                            parent_id: None,
                            title: title.clone(),
                            select: focus,
                        },
                    );
                    ws_fx.merge(c_fx);
                    self.workspace.window(target_wid).and_then(|w| {
                        w.tab_tree()
                            .root_tabs
                            .iter()
                            .rev()
                            .copied()
                            .find(|tid| !before_roots.contains(tid))
                    })
                } else {
                    None
                };

                let mut opened = Vec::new();
                let is_standalone = self.settings.profile().is_standalone;
                for raw_url in &urls {
                    let trimmed = raw_url.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let expanded = self.settings.expand_short_protocol(trimmed);
                    let effective = expanded.as_deref().unwrap_or(trimmed);
                    if let Some((parsed_nav, fetch_task)) = self.router.as_mut().parse_url(
                        effective,
                        None,
                        false,
                        &self.settings,
                        is_standalone,
                    ) {
                        fx.plugin_tasks.extend(fetch_task);
                        let nav = Self::with_nav_focus(
                            parsed_nav,
                            focus && parent_container.is_none(),
                        );
                        ws_fx.merge(self.exec_nav_in_window(target_wid, parent_container, nav));
                        opened.push(raw_url.clone());
                    } else if let Ok(validated) =
                        scry_plugin_sdk::validate_external_http_url(effective)
                    {
                        let unclaimed_route = PluginRoute::unclaimed(&validated);
                        let title = unclaimed_route.title.clone();
                        let nav = NavAction::FocusOrOpen {
                            route: unclaimed_route,
                            title,
                            focus: focus && parent_container.is_none(),
                        };
                        ws_fx.merge(self.exec_nav_in_window(target_wid, parent_container, nav));
                        opened.push(raw_url.clone());
                    }
                }
                fx.merge(self.commit_workspace_effects(ws_fx));
                if !opened.is_empty() && self.os_focused_window != Some(target_wid) {
                    fx.request_user_attention = Some(target_wid);
                }
                (
                    IpcRpcResponse::Opened {
                        urls: opened,
                        container_title,
                    },
                    fx,
                )
            }
        }
    }

    pub(super) fn commit_workspace_effects(
        &mut self,
        ws_fx: WorkspaceEffects<RuntimeWindowId, PluginRoute>,
    ) -> HostEffects {
        let mut fx = HostEffects::none();
        for wid in &ws_fx.closed_windows {
            if self.os_focused_window == Some(*wid) {
                self.os_focused_window = None;
            }
            self.chrome.remove(wid);
            self.sidebar_widths.remove(wid);
            self.media.remove_surface_pass(wid.as_u64());
            let _ = self.close_active_modal_for_window(*wid);
            fx.closed_windows.push(*wid);
        }
        for (wid, geom) in &ws_fx.opened_windows {
            if let Some(win) = self.workspace.window(*wid) {
                self.chrome
                    .insert(*wid, RuntimeWindowChrome::for_tree(win.tab_tree()));
                self.sidebar_widths
                    .insert(*wid, self.settings.sidebar_width);
            }
            fx.opened_windows.push((*wid, *geom));
        }
        if ws_fx.focused_window.is_some()
            || !ws_fx.activated_tabs.is_empty()
            || !ws_fx.stashed_tabs.is_empty()
            || !ws_fx.closed_windows.is_empty()
        {
            self.cancel_hint_mode();
        }
        if ws_fx.focused_window.is_some() {
            fx.focused_window = ws_fx.focused_window;
        }
        if ws_fx.matched_existing_tab.is_some() {
            fx.matched_existing_tab = ws_fx.matched_existing_tab;
        }
        for (tid, maybe_route, is_priv) in &ws_fx.stashed_tabs {
            self.search_states.remove(tid);
            if *is_priv {
                let in_closed_private_window = self
                    .workspace
                    .private_closed_windows()
                    .iter()
                    .any(|entry| entry.window.nodes.contains_key(tid));
                if in_closed_private_window {
                    self.unified_feeds.stash_tab(*tid, true);
                    self.unified_feed_filters.stash_tab(*tid, true);
                    self.folder_overview_scrolls.stash_tab(*tid, true);
                } else {
                    self.unified_feeds.remove(*tid);
                    self.unified_feed_filters.remove(*tid);
                    self.folder_overview_scrolls.remove(*tid);
                    let purged = self.media.purge_tab_ephemeral(*tid);
                    fx.purged_private_media_keys.extend(purged);
                }
            } else {
                self.unified_feeds.stash_tab(*tid, false);
                self.unified_feed_filters.stash_tab(*tid, false);
                self.folder_overview_scrolls.stash_tab(*tid, false);
                let purged_origs = self.media.purge_tab_ephemeral_originals(*tid);
                fx.purged_private_media_keys.extend(purged_origs);
            }
            for ch in self.chrome.values_mut() {
                ch.clear_tab_ephemeral(*tid);
            }
            if *is_priv {
                self.sandbox_clipboard = None;
            }
            if let Some(r) = maybe_route {
                let eff_priv =
                    *is_priv || self.router.as_ref().is_tab_private_in(&r.plugin_id, *tid);
                fx.view_events.push(ViewLifecycleStep::TabStashed {
                    plugin_id: Some(r.plugin_id.clone()),
                    tab_id: *tid,
                    is_private: eff_priv,
                });
                if *is_priv {
                    fx.view_events
                        .push(ViewLifecycleStep::NotifyPrivateTabClosed {
                            except_plugin_id: r.plugin_id.clone(),
                            tab_id: *tid,
                        });
                }
            } else {
                let eff_priv = *is_priv || self.router.as_ref().is_tab_private_any(*tid);
                fx.view_events.push(ViewLifecycleStep::TabStashed {
                    plugin_id: None,
                    tab_id: *tid,
                    is_private: eff_priv,
                });
            }
        }
        for tid in &ws_fx.discarded_tabs {
            self.search_states.remove(tid);
            self.tab_toasts.remove(tid);
            self.latest_toast_screenshot_seq.remove(tid);
            self.unified_feeds.remove(*tid);
            self.unified_feed_filters.remove(*tid);
            self.folder_overview_scrolls.remove(*tid);
            let purged = self.media.purge_tab_ephemeral(*tid);
            fx.purged_private_media_keys.extend(purged);
            for ch in self.chrome.values_mut() {
                ch.clear_tab_ephemeral(*tid);
            }
            fx.view_events.push(ViewLifecycleStep::TabClosed { tab_id: *tid });
        }
        for (wid, tid, _, is_priv) in &ws_fx.restored_tabs {
            if self
                .workspace
                .window(*wid)
                .and_then(|w| w.tab_tree().nodes.get(tid))
                .is_some_and(|n| n.is_container())
            {
                let _ = self.unified_feeds.restore_tab(*tid, *is_priv);
                let _ = self.unified_feed_filters.restore_tab(*tid, *is_priv);
                let _ = self.folder_overview_scrolls.restore_tab(*tid, *is_priv);
            }
        }
        for wid in self.workspace.window_ids().to_vec() {
            if let Some(win) = self.workspace.window(wid) {
                let tree = win.tab_tree();
                for (&tid, node) in &tree.nodes {
                    if node.is_container() {
                        let is_priv = tree.is_private_window || node.is_private;
                        let _ = self.unified_feeds.activate_or_open(tid, is_priv, false);
                        let _ = self.unified_feed_filters.restore_tab(tid, is_priv);
                        let _ = self.folder_overview_scrolls.restore_tab(tid, is_priv);
                    }
                }
            }
        }
        for (_, tid, route, _) in &ws_fx.background_opened_tabs {
            let had_other_owner = self
                .router
                .as_ref()
                .any_other_plugin_has_live_tab(Some(&route.plugin_id), *tid);
            if had_other_owner {
                let purged = self.media.purge_tab_ephemeral(*tid);
                fx.purged_private_media_keys.extend(purged);
            }
            fx.view_events.push(ViewLifecycleStep::TabViewReset {
                except_plugin_id: Some(route.plugin_id.clone()),
                tab_id: *tid,
                evict_media: had_other_owner,
            });
        }
        for (wid, tid, kind, _) in &ws_fx.activated_tabs {
            let keep_pid = match kind {
                ShellTabKind::View(r) => Some(r.plugin_id.clone()),
                ShellTabKind::Container => self
                    .workspace
                    .window(*wid)
                    .and_then(|win| self.homogeneous_container_plugin(win.tab_tree(), *tid))
                    .map(|(pid, _)| pid.to_string()),
                ShellTabKind::Blank => None,
            };
            let had_other_owner = self
                .router
                .as_ref()
                .any_other_plugin_has_live_tab(keep_pid.as_deref(), *tid);
            if had_other_owner {
                let purged = self.media.purge_tab_ephemeral(*tid);
                fx.purged_private_media_keys.extend(purged);
            }
            fx.view_events.push(ViewLifecycleStep::TabViewReset {
                except_plugin_id: keep_pid,
                tab_id: *tid,
                evict_media: had_other_owner,
            });
        }
        let live_tab_ids = self.workspace.all_live_tab_ids();
        let retained = self.workspace.retained_closed_tab_ids();
        for tid in self.unified_feeds.live_ids() {
            if !live_tab_ids.contains(&tid) {
                if retained.contains(&tid) {
                    let in_priv_win = self
                        .workspace
                        .private_closed_windows()
                        .iter()
                        .any(|entry| entry.window.nodes.contains_key(&tid));
                    self.unified_feeds.stash_tab(tid, in_priv_win);
                } else {
                    self.unified_feeds.remove(tid);
                }
            }
        }
        for tid in self.folder_overview_scrolls.live_ids() {
            if !live_tab_ids.contains(&tid) {
                if retained.contains(&tid) {
                    let in_priv_win = self
                        .workspace
                        .private_closed_windows()
                        .iter()
                        .any(|entry| entry.window.nodes.contains_key(&tid));
                    self.folder_overview_scrolls.stash_tab(tid, in_priv_win);
                } else {
                    self.folder_overview_scrolls.remove(tid);
                }
            }
        }
        for tid in self.unified_feed_filters.live_ids() {
            if !live_tab_ids.contains(&tid) {
                if retained.contains(&tid) {
                    let in_priv_win = self
                        .workspace
                        .private_closed_windows()
                        .iter()
                        .any(|entry| entry.window.nodes.contains_key(&tid));
                    self.unified_feed_filters.stash_tab(tid, in_priv_win);
                } else {
                    self.unified_feed_filters.remove(tid);
                }
            }
        }
        if ws_fx.closed_history_changed
            || !ws_fx.stashed_tabs.is_empty()
            || !ws_fx.discarded_tabs.is_empty()
        {
            self.unified_feeds.prune_closed(&retained);
            self.unified_feed_filters.prune_closed(&retained);
            self.folder_overview_scrolls.prune_closed(&retained);
            let mut keep_ephemeral_tabs = live_tab_ids.clone();
            keep_ephemeral_tabs.extend(retained.iter().copied());
            let pruned_ephem = self.media.prune_closed_ephemeral_tabs(&keep_ephemeral_tabs);
            fx.purged_private_media_keys.extend(pruned_ephem);
            fx.view_events.push(ViewLifecycleStep::PruneClosed);
        }
        let closed_any_private_tab = ws_fx.stashed_tabs.iter().any(|(_, _, is_priv)| *is_priv);
        let no_private_left =
            ws_fx.all_private_closed || (closed_any_private_tab && !self.workspace.has_any_private_context());
        if no_private_left {
            if matches!(self.active_modal, crate::shell_core::ActiveModal::MediaLightbox(_))
                && self.media_lightbox.is_private
            {
                let _ = self.close_active_modal_internal();
            }
            let live_tabs = self.workspace.all_live_tab_ids();
            self.pending_saved_media_exports.retain(|_, req| {
                req.tab_id.is_none_or(|tid| live_tabs.contains(&tid))
            });
            self.private_screenshot_epoch.fetch_add(1, Ordering::AcqRel);
            if self.clipboard_holds_private_screenshot {
                self.clipboard_holds_private_screenshot = false;
                fx.clear_private_clipboard = true;
            }
        }
        if ws_fx.all_private_closed {
            self.purge_private_open_tabs_search();
            self.sandbox_clipboard = None;
            self.unified_feeds.purge_all_private();
            self.unified_feed_filters.purge_all_private();
            self.folder_overview_scrolls.purge_all_private();
            let purged = self.media.clear_private();
            fx.purged_private_media_keys.extend(purged);
            fx.view_events.push(ViewLifecycleStep::PurgeAllPrivate);
        }
        let mut activated_archive_filters: Option<(Option<String>, Option<String>, Option<String>)> =
            None;
        let mut visits_to_record: Vec<(PluginRoute, String, bool)> = Vec::new();
        for (wid, tid, kind, _) in &ws_fx.activated_tabs {
            if let ShellTabKind::View(r) = kind {
                if r.is_archive() {
                    activated_archive_filters = Some((
                        r.archive_plugin_filter().map(str::to_string),
                        r.archive_site_filter().map(str::to_string),
                        r.archive_container_filter().map(str::to_string),
                    ));
                } else if let Some(win) = self.workspace.window(*wid) {
                    let is_priv = win.is_private_window()
                        || win
                            .tab_tree()
                            .nodes
                            .get(tid)
                            .is_some_and(|n| n.is_private);
                    let title = win
                        .tab_tree()
                        .nodes
                        .get(tid)
                        .map(|n| n.title.clone())
                        .unwrap_or_else(|| r.title.clone());
                    visits_to_record.push((r.clone(), title, is_priv));
                }
            }
            if let Some(win) = self.workspace.window(*wid) {
                self.chrome
                    .entry(*wid)
                    .or_default()
                    .sync_url_from_tree(win.tab_tree());
            }
        }
        for (route, title, is_priv) in visits_to_record {
            self.record_visit_history_for_route(&route, &title, is_priv);
        }
        // Prune ContextSidebar state for closed windows and notify plugins when an activated
        // tab's ContextSidebar is visible.
        let live_wids: HashSet<RuntimeWindowId> = self.workspace.window_ids().iter().copied().collect();
        self.context_sidebars.retain(|wid, _| live_wids.contains(wid));
        let mut notified_context_wids = HashSet::new();
        for (wid, _, _, _) in &ws_fx.activated_tabs {
            if notified_context_wids.insert(*wid) {
                fx.merge(self.notify_context_sidebar_visible(*wid));
            }
        }
        if let Some((plug_opt, site_opt, container_opt)) = activated_archive_filters {
            let plugin_changed = self.archive_explorer.plugin_filter != plug_opt;
            let site_changed = self.archive_explorer.site_filter != site_opt;
            let container_changed = self.archive_explorer.container_filter != container_opt;
            self.archive_explorer.plugin_filter = plug_opt;
            self.archive_explorer.site_filter = site_opt;
            self.archive_explorer.container_filter = container_opt;
            if plugin_changed {
                self.archive_explorer.available_sites.clear();
                self.archive_explorer.available_containers.clear();
            } else if site_changed {
                self.archive_explorer.available_containers.clear();
            }
            if plugin_changed || site_changed || container_changed {
                self.archive_explorer.set_focused_idx(0);
                fx.archive_scroll_ops.push(scry_plugin_sdk::ScrollOp::ScrollToY(0.0));
            }
            self.archive_explorer.pending_delete = None;
            fx.merge(self.spawn_archive_explorer_refresh());
        }
        self.sync_media_active_tabs();
        if let Some(affected) = ws_fx.affected_tab
            && let Some(wid) = self.workspace.window_containing_tab(affected)
            && let Some(win) = self.workspace.window(wid)
            && win.active_tab_id() == Some(affected)
            && win.active_tab().is_some_and(|n| n.kind.is_blank())
        {
            self.chrome
                .entry(wid)
                .or_default()
                .sync_url_from_tree(win.tab_tree());
        }

        fx.merge(self.sync_dockable_panel_pins(ws_fx.all_private_closed));

        let is_standalone = self.settings.profile().is_standalone;
        let custom = &self.custom_container_plugins;
        let steps = self
            .router
            .as_mut()
            .reconcile_detailed_with_container_filter(
                &self.workspace,
                &ws_fx,
                self.current_modifiers,
                &mut self.media,
                &self.settings,
                is_standalone,
                |pid| custom.as_ref().is_none_or(|s| s.contains(pid)),
            );
        let mut notified_containers = HashSet::new();
        for step in steps {
            let skip_cid = match &step.event {
                Some(
                    PluginEvent::ContainerActivated { container_id, .. }
                    | PluginEvent::ContainerChildrenChanged { container_id, .. }
                    | PluginEvent::ContainerInputsChanged { container_id, .. },
                ) => {
                    notified_containers.insert(*container_id);
                    Some(*container_id)
                }
                _ => None,
            };
            if let Some(ev) = step.event {
                fx.view_events.push(ViewLifecycleStep::PluginEvent {
                    plugin_id: step.plugin_id.clone(),
                    ctx: step.ctx,
                    event: ev,
                    tab_reset: step.tab_reset,
                    scroll_intents: step.outcome.scroll_intents.clone(),
                });
            }
            fx.merge(self.apply_plugin_outcome_with_skip(
                Some(&step.plugin_id),
                step.outcome,
                skip_cid,
            ));
        }

        let (sync_fx, _) = self.refresh_and_sync_plugin_merged_containers(
            None,
            &HashSet::new(),
            &notified_containers,
        );
        fx.merge(sync_fx);

        fx.merge(self.close_inactive_tab_scoped_panels());

        if ws_fx.session_dirty
            && let Some(json) = self.workspace.to_session_json()
        {
            self.settings.persist_session_json(&json);
            fx.session_saved = true;
        }
        fx
    }

    pub(super) fn refresh_and_sync_plugin_merged_containers(
        &mut self,
        mutated_plugin_id: Option<&str>,
        mutated_tabs: &HashSet<TabId>,
        skip_containers: &HashSet<TabId>,
    ) -> (HostEffects, HashSet<TabId>) {
        if self.syncing_container_inputs {
            return (HostEffects::none(), HashSet::new());
        }

        struct OpenMergedContainerDesc {
            window_id: RuntimeWindowId,
            container_id: TabId,
            is_private: bool,
            plugin_id: String,
            descendants: Vec<(TabId, PluginRoute)>,
        }

        let mut current_open: Vec<OpenMergedContainerDesc> = Vec::new();
        for &wid in self.workspace.window_ids() {
            let Some(win) = self.workspace.window(wid) else {
                continue;
            };
            let tree = win.tab_tree();
            for (&cid, node) in &tree.nodes {
                if !node.is_container()
                    || !matches!(
                        node.container_view_mode,
                        ContainerViewMode::Auto | ContainerViewMode::PluginMerged
                    )
                {
                    continue;
                }
                let Some((pid, desc_refs)) = self.homogeneous_container_plugin(tree, cid) else {
                    continue;
                };
                if !self.router.as_ref().plugin_has_live_tab(pid, cid) {
                    continue;
                }
                let is_priv = tree.is_private_window || node.is_private;
                let desc_owned: Vec<(TabId, PluginRoute)> = desc_refs
                    .into_iter()
                    .map(|(tid, r)| (tid, r.clone()))
                    .collect();
                current_open.push(OpenMergedContainerDesc {
                    window_id: wid,
                    container_id: cid,
                    is_private: is_priv,
                    plugin_id: pid.to_string(),
                    descendants: desc_owned,
                });
            }
        }

        let live_cids: HashSet<TabId> = current_open.iter().map(|c| c.container_id).collect();
        self.plugin_merged_containers
            .retain(|cid, _| live_cids.contains(cid));

        let mut to_notify = Vec::new();
        for OpenMergedContainerDesc {
            window_id: wid,
            container_id: cid,
            is_private: is_priv,
            plugin_id: pid,
            descendants: desc_owned,
        } in current_open
        {
            let desc_changed = self
                .plugin_merged_containers
                .get(&cid)
                .is_some_and(|(prev_pid, prev_desc)| prev_pid != &pid || prev_desc != &desc_owned);
            let child_state_mutated = mutated_plugin_id == Some(pid.as_str())
                && desc_owned
                    .iter()
                    .any(|(tid, _)| mutated_tabs.contains(tid));
            self.plugin_merged_containers
                .insert(cid, (pid.clone(), desc_owned.clone()));
            if !skip_containers.contains(&cid) && (desc_changed || child_state_mutated) {
                to_notify.push((wid, cid, is_priv, pid, desc_owned));
            }
        }

        let mut fx = HostEffects::none();
        let mut notified = HashSet::new();
        if !to_notify.is_empty() {
            self.syncing_container_inputs = true;
            for (wid, cid, is_priv, pid, desc_owned) in to_notify {
                notified.insert(cid);
                let mut ctx = self.make_plugin_update_ctx(Some(wid));
                ctx.is_private = is_priv;
                fx.merge(self.dispatch_plugin_event_and_record(
                    &pid,
                    ctx,
                    PluginEvent::ContainerInputsChanged {
                        container_id: cid,
                        descendants: desc_owned,
                        is_private: is_priv,
                    },
                ));
                let _ = self.router.as_mut().take_plugin_mutated_tabs(&pid);
            }
            self.syncing_container_inputs = false;
        }
        (fx, notified)
    }

    pub(super) fn sync_media_active_tabs(&self) {
        let mut active_tabs = HashSet::new();
        for &wid in self.workspace.window_ids() {
            if let Some(win) = self.workspace.window(wid)
                && let Some(aid) = win.active_tab_id()
            {
                active_tabs.insert(aid);
                if win
                    .tab_tree()
                    .nodes
                    .get(&aid)
                    .is_some_and(|n| n.is_container())
                {
                    let mut desc = Vec::new();
                    crate::router::collect_view_descendants(win.tab_tree(), aid, &mut desc);
                    active_tabs.extend(desc.into_iter().map(|(tid, _)| tid));
                }
            }
        }
        self.media.set_active_tabs(active_tabs);
    }

    pub(super) fn step_search_internal(
        &mut self,
        window_override: Option<RuntimeWindowId>,
        forward: bool,
    ) -> HostEffects {
        let mut fx = HostEffects::none();
        let Some(wid) = resolve_target_window(&self.workspace, window_override) else {
            return fx;
        };
        let Some(active_id) = self.workspace.window(wid).and_then(|w| w.active_tab_id()) else {
            return fx;
        };
        let q = self
            .search_states
            .get(&active_id)
            .map(|s| s.query.clone())
            .unwrap_or_default();
        if let Some(pid) = self
            .workspace
            .window(wid)
            .and_then(|w| self.active_plugin_for_tree(w.tab_tree()))
            .map(str::to_string)
        {
            let ctx = self.make_plugin_update_ctx(Some(wid));
            return self.dispatch_plugin_event_and_record(
                &pid,
                ctx,
                PluginEvent::SearchStep {
                    tab_id: active_id,
                    forward,
                    query: q,
                },
            );
        }
        if self.active_unified_feed_container(Some(wid)) == Some(active_id)
            && !q.trim().is_empty()
            && let Some((feed_items, is_priv)) = self.workspace.window(wid).map(|win| {
                let tree = win.tab_tree();
                let priv_flag = tree.is_private_window
                    || tree.nodes.get(&active_id).is_some_and(|n| n.is_private);
                (
                    self.collect_sorted_unified_feed_items(tree, active_id),
                    priv_flag,
                )
            })
        {
            let hits = crate::text_matcher::matching_feed_item_indices(&feed_items, &q);
            if !hits.is_empty() {
                let uf = self.unified_feeds.entry_or_default(active_id, is_priv);
                uf.clamp_focus_index(feed_items.len());
                let prev_idx = uf.focused_idx;
                let prev_scroll_y = uf.scroll_y;
                if let Some(target) = uf.step_search_match(&hits, forward) {
                    let (index, mode) = match target {
                        scry_core::StreamScrollTarget::AlignEdge {
                            index, align_top, ..
                        } => (index, ScrollAlignMode::AlignEdge { align_top }),
                        scry_core::StreamScrollTarget::FocusStep { index, is_down, .. } => {
                            (index, ScrollAlignMode::FocusStep { is_down })
                        }
                        _ => (uf.focused_idx, ScrollAlignMode::AlignEdge { align_top: true }),
                    };
                    if index != prev_idx
                        && let Some(prev_item) = feed_items.get(prev_idx)
                    {
                        uf.jump_list
                            .record_jump(scry_core::StreamJumpEntry::root(
                                prev_item.stable_u64_key(),
                                prev_scroll_y,
                            ));
                    }
                    let item_key = feed_items
                        .get(index)
                        .map_or(index as u64, FeedItem::stable_u64_key);
                    fx.unified_feed_scroll_ops.push((
                        active_id,
                        ScrollOp::AlignItem {
                            item_key,
                            sub_path: None,
                            slot: ScrollSlot::Card,
                            mode,
                        },
                    ));
                }
            }
        }
        fx
    }

    pub(super) fn close_search_internal(&mut self, wid: RuntimeWindowId) -> HostEffects {
        if let Some(ch) = self.chrome.get_mut(&wid) {
            ch.is_search_open = false;
        }
        let Some(active_id) = self.workspace.window(wid).and_then(|w| w.active_tab_id()) else {
            return HostEffects::none();
        };
        if let Some(st) = self.search_states.get_mut(&active_id) {
            st.highlight_enabled = false;
        }
        if let Some(pid) = self
            .workspace
            .window(wid)
            .and_then(|w| self.active_plugin_for_tree(w.tab_tree()))
            .map(str::to_string)
        {
            let ctx = self.make_plugin_update_ctx(Some(wid));
            return self.dispatch_plugin_event_and_record(
                &pid,
                ctx,
                PluginEvent::SearchClosed { tab_id: active_id },
            );
        }
        HostEffects::none()
    }
}
