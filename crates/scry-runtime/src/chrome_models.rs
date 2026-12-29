//! Toolkit-independent `Sidebar` and default-tab (`Blank`, `DormantPlugin`, `UnclaimedUrl`,
//! `Container` mode bar & `FolderOverview`) view models projected by [`crate::ShellCore`].

use scry_core::{
    ClosedHistorySlice, ContainerViewMode, FeedItem, FlatTabItem, RouteMeta, ShellTabKind,
    SidebarTabStyle, TabBadge, TabId, TabTree,
};

use crate::route::PluginHeaderAction;
use crate::shell_core::resolve_container_view_mode;
use crate::workspace::RuntimeWindowId;

/// Semantic visual category for a rolled-up `TabBadge` pill in the `Sidebar` or `FolderOverview`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarBadgeKind {
    Alert,
    Highlight,
    Unread,
}

/// Pre-formatted `TabBadge` pill view model shared across GUI frontends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarBadgeModel {
    pub kind: SidebarBadgeKind,
    pub label: String,
}

/// Formats a rolled-up `(alert_label, primary_count, highlight_count, highlight_label)` tuple into
/// a domain-neutral [`SidebarBadgeModel`].
pub fn project_badge_model(
    alert_label: Option<&str>,
    primary_count: usize,
    highlight_count: usize,
    highlight_label: Option<&str>,
) -> Option<SidebarBadgeModel> {
    if let Some(alert) = alert_label {
        return Some(SidebarBadgeModel {
            kind: SidebarBadgeKind::Alert,
            label: alert.to_string(),
        });
    }
    if primary_count > 0 || highlight_count > 0 {
        if highlight_count > 0 {
            let hl_lbl = highlight_label.unwrap_or("You");
            let label = if primary_count > 0 {
                format!("+{primary_count} ({highlight_count} {hl_lbl})")
            } else {
                format!("{highlight_count} {hl_lbl}")
            };
            Some(SidebarBadgeModel {
                kind: SidebarBadgeKind::Highlight,
                label,
            })
        } else {
            Some(SidebarBadgeModel {
                kind: SidebarBadgeKind::Unread,
                label: format!("+{primary_count}"),
            })
        }
    } else {
        None
    }
}

/// Formats an individual `TabBadge` (non-rolled-up, e.g. for `FolderOverview` rows).
pub fn project_node_badge_model(badge: &TabBadge) -> Option<SidebarBadgeModel> {
    project_badge_model(
        badge.alert_label.as_deref(),
        badge.primary_count,
        badge.highlight_count,
        badge.highlight_label.as_deref(),
    )
}

/// Toolkit-free projected row for a visible tab in a window's `Sidebar`.
#[derive(Debug, Clone, PartialEq)]
pub struct SidebarRowModel {
    pub id: TabId,
    pub depth: usize,
    pub indent_px: f32,
    pub title: String,
    pub prefix: String,
    pub display_label: String,
    pub is_active: bool,
    pub is_selected: bool,
    pub is_private: bool,
    pub is_container: bool,
    pub has_children: bool,
    pub is_collapsed: bool,
    pub watched: bool,
    pub has_dead_in_subtree: bool,
    pub descendant_count: usize,
    pub badge: Option<SidebarBadgeModel>,
}

fn format_sidebar_row_prefix<R>(item: &FlatTabItem<R>) -> String {
    let tree_prefix = if item.is_container || item.has_children {
        if item.is_collapsed {
            "▶ "
        } else {
            "▼ "
        }
    } else if item.depth > 0 {
        "↳ "
    } else {
        ""
    };
    tree_prefix.to_string()
}

/// Projects the flattened visible tab hierarchy of `tab_tree` into [`SidebarRowModel`]s with
/// prefixes, indentation, descendant counts, and rolled-up [`SidebarBadgeModel`]s.
pub fn project_sidebar_rows<R: RouteMeta + Clone>(tab_tree: &TabTree<R>) -> Vec<SidebarRowModel> {
    let flat = tab_tree.flatten_visible();
    let mut rows = Vec::with_capacity(flat.len());
    for item in flat {
        let prefix = format_sidebar_row_prefix(&item);
        let display_label = format!("{prefix}{}", item.title);
        let badge = project_badge_model(
            item.badge.alert_label.as_deref(),
            item.total_primary_count,
            item.total_highlight_count,
            item.effective_highlight_label.as_deref(),
        );
        let descendant_count = tab_tree.count_descendants(item.id);
        rows.push(SidebarRowModel {
            id: item.id,
            depth: item.depth,
            indent_px: (item.depth as f32) * 12.0,
            title: item.title,
            prefix,
            display_label,
            is_active: item.is_active,
            is_selected: tab_tree.is_tab_selected(item.id),
            is_private: item.is_private,
            is_container: item.is_container,
            has_children: item.has_children,
            is_collapsed: item.is_collapsed,
            watched: item.watched,
            has_dead_in_subtree: item.has_dead_in_subtree,
            descendant_count,
            badge,
        });
    }
    rows
}

/// Toolkit-free enablement state for every action in a tab's right-click context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SidebarContextMenuModel {
    pub tab_id: TabId,
    /// Number of tabs in `TabSelection` when right-clicking a selected tab (`>= 2` = batch mode).
    pub selected_count: usize,
    pub can_new_child_tab: bool,
    pub can_new_private_child_tab: bool,
    pub can_new_private_window: bool,
    pub can_rename: bool,
    pub is_watched: bool,
    pub can_toggle_watch: bool,
    pub can_move_to_new_window: bool,
    pub can_move_up: bool,
    pub can_move_down: bool,
    pub can_increase_indent: bool,
    pub can_decrease_indent: bool,
    pub can_promote_children: bool,
    pub can_close_child_tabs: bool,
    pub can_close_dead_tabs: bool,
    pub can_close_tab: bool,
}

/// Computes the right-click context-menu enablement model for `tab_id` inside `tab_tree`.
pub fn project_tab_context_menu<R>(
    tab_tree: &TabTree<R>,
    tab_id: TabId,
    multi_window: bool,
) -> Option<SidebarContextMenuModel> {
    let node = tab_tree.nodes.get(&tab_id)?;
    let is_batch = tab_tree.selected_tabs.len() >= 2 && tab_tree.is_tab_selected(tab_id);
    if is_batch {
        let roots = tab_tree.maximal_selected_roots();
        let root_set: std::collections::HashSet<TabId> = roots.iter().copied().collect();
        let leaves_remaining = tab_tree.root_tabs.iter().any(|r| !root_set.contains(r));
        let can_indent = roots
            .first()
            .is_some_and(|&first| tab_tree.can_increase_indent(first));
        let can_outdent = roots.iter().any(|&r| tab_tree.can_decrease_indent(r));
        let can_promote_children = roots.iter().any(|&r| tab_tree.can_promote_children(r));
        let can_move_up = tab_tree.can_move_tabs_up(&roots);
        let can_move_down = tab_tree.can_move_tabs_down(&roots);
        return Some(SidebarContextMenuModel {
            tab_id,
            selected_count: tab_tree.selected_tab_count(),
            can_new_child_tab: false,
            can_new_private_child_tab: false,
            can_new_private_window: false,
            can_rename: false,
            is_watched: false,
            can_toggle_watch: false,
            can_move_to_new_window: multi_window && leaves_remaining,
            can_move_up,
            can_move_down,
            can_increase_indent: can_indent,
            can_decrease_indent: can_outdent,
            can_promote_children,
            can_close_child_tabs: false,
            can_close_dead_tabs: false,
            can_close_tab: true,
        });
    }
    let has_children = !node.children.is_empty();
    let has_dead_in_subtree = tab_tree.has_dead_tabs_in_subtree(tab_id);
    Some(SidebarContextMenuModel {
        tab_id,
        selected_count: 0,
        can_new_child_tab: true,
        can_new_private_child_tab: true,
        can_new_private_window: multi_window,
        can_rename: true,
        is_watched: node.watched,
        can_toggle_watch: true,
        can_move_to_new_window: multi_window && tab_tree.can_move_to_new_window(tab_id),
        can_move_up: tab_tree.can_move_up(tab_id),
        can_move_down: tab_tree.can_move_down(tab_id),
        can_increase_indent: tab_tree.can_increase_indent(tab_id),
        can_decrease_indent: tab_tree.can_decrease_indent(tab_id),
        can_promote_children: has_children,
        can_close_child_tabs: has_children,
        can_close_dead_tabs: has_dead_in_subtree,
        can_close_tab: true,
    })
}

/// Projected row for a recently closed tab subtree in the `Sidebar` history drawer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedTabHistoryRowModel {
    pub index: usize,
    pub icon_id: scry_core::IconId,
    pub title: String,
    pub descendant_count: usize,
    pub display_label: String,
}

/// Projected row for a recently closed browser window in the `Sidebar` history drawer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedWindowHistoryRowModel {
    pub index: usize,
    pub icon_id: scry_core::IconId,
    pub tab_count: usize,
    pub display_title: String,
    pub display_label: String,
}

/// Toolkit-free view model for the `Sidebar` closed-tabs and closed-windows history drawer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarClosedHistoryModel {
    pub is_private_scope: bool,
    pub header_label: &'static str,
    pub tabs: Vec<ClosedTabHistoryRowModel>,
    pub windows: Vec<ClosedWindowHistoryRowModel>,
}

impl SidebarClosedHistoryModel {
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty() && self.windows.is_empty()
    }
}

/// Projects `closed_history` into most-recent-first window (up to 15) and tab (up to 25) entries.
pub fn project_closed_history<R: RouteMeta>(
    closed_history: ClosedHistorySlice<'_, R>,
) -> SidebarClosedHistoryModel {
    let header_label = if closed_history.is_private_scope {
        "RECENTLY CLOSED PRIVATE"
    } else {
        "RECENTLY CLOSED"
    };
    let windows = closed_history
        .windows
        .iter()
        .enumerate()
        .rev()
        .take(15)
        .map(|(index, entry)| {
            let display_title = entry.display_title();
            let display_label = display_title.clone();
            ClosedWindowHistoryRowModel {
                index,
                icon_id: scry_core::IconId::WindowRestore,
                tab_count: entry.window.nodes.len(),
                display_title,
                display_label,
            }
        })
        .collect();
    let tabs = closed_history
        .tabs
        .iter()
        .enumerate()
        .rev()
        .take(25)
        .map(|(index, entry)| {
            let icon_id = entry
                .subtree
                .root_node()
                .map(|n| match &n.kind {
                    ShellTabKind::Container => scry_core::IconId::Folder,
                    ShellTabKind::Blank | ShellTabKind::View(_) => scry_core::IconId::FileLines,
                })
                .unwrap_or(scry_core::IconId::FileLines);
            let title = entry.title().to_string();
            let descendant_count = entry.descendant_count();
            let display_label = if descendant_count > 0 {
                format!("{title} (+{descendant_count})")
            } else {
                title.clone()
            };
            ClosedTabHistoryRowModel {
                index,
                icon_id,
                title,
                descendant_count,
                display_label,
            }
        })
        .collect();
    SidebarClosedHistoryModel {
        is_private_scope: closed_history.is_private_scope,
        header_label,
        tabs,
        windows,
    }
}

/// Ordered button slot in the `Sidebar`'s top action row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarHeaderButtonModel {
    Plugin {
        plugin_id: String,
        action_id: String,
        icon: String,
        label: String,
        is_active: bool,
    },
    HistoryToggle {
        is_active: bool,
    },
    ContextSidebarToggle {
        is_active: bool,
    },
    MinimapToggle {
        is_active: bool,
    },
    OpenSettings {
        is_active: bool,
    },
}

/// Builds the ordered `Sidebar` top action row (`Plugin` actions, `History`, `Settings`).
pub fn project_sidebar_header_buttons(
    plugin_actions: Vec<(String, PluginHeaderAction)>,
    is_history_open: bool,
    is_settings_active: bool,
) -> Vec<SidebarHeaderButtonModel> {
    let mut buttons = Vec::with_capacity(plugin_actions.len() + 2);
    for (plugin_id, act) in plugin_actions {
        buttons.push(SidebarHeaderButtonModel::Plugin {
            plugin_id,
            action_id: act.action_id,
            icon: act.icon,
            label: act.label,
            is_active: act.is_active,
        });
    }
    buttons.push(SidebarHeaderButtonModel::HistoryToggle {
        is_active: is_history_open,
    });
    buttons.push(SidebarHeaderButtonModel::OpenSettings {
        is_active: is_settings_active,
    });
    buttons
}

/// Complete toolkit-free view model for a browser window's `Sidebar`.
#[derive(Debug, Clone, PartialEq)]
pub struct SidebarViewModel {
    pub window_id: RuntimeWindowId,
    pub is_private_window: bool,
    pub tabs_header_label: &'static str,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub url_input: String,
    pub url_placeholder: String,
    pub header_buttons: Vec<SidebarHeaderButtonModel>,
    pub is_history_open: bool,
    pub closed_history: Option<SidebarClosedHistoryModel>,
    pub rows: Vec<SidebarRowModel>,
    pub selected_tab_count: usize,
    pub context_menu: Option<SidebarContextMenuModel>,
    pub renaming_tab: Option<TabId>,
    pub renaming_title: String,
    pub ui_font_size: u16,
    pub tab_font_size: u16,
    pub tab_style: SidebarTabStyle,
    pub smooth_wheel_scrolling: bool,
}

/// Toolkit-free view model for a `ShellTabKind::Blank` tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlankTabViewModel {
    pub is_private: bool,
    pub heading: &'static str,
    pub subtitle: String,
    pub open_url_label: &'static str,
}

pub fn project_blank_tab_model(is_private: bool, url_hint: &str) -> BlankTabViewModel {
    let heading = if is_private {
        "Private Tab"
    } else {
        "New Tab"
    };
    let subtitle = if is_private {
        "Ephemeral session — closed tabs stay out of persistent history.".to_string()
    } else {
        url_hint.to_string()
    };
    BlankTabViewModel {
        is_private,
        heading,
        subtitle,
        open_url_label: "Open URL Bar",
    }
}

/// Toolkit-free view model for a non-destructive dormant plugin tab placeholder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DormantPluginViewModel {
    pub plugin_id: String,
    pub plugin_name: String,
    pub tab_title: String,
    pub heading: &'static str,
    pub headline: String,
    pub subtitle: String,
    pub enable_label: &'static str,
    pub manage_label: &'static str,
    pub manage_section: &'static str,
}

pub fn project_dormant_plugin_model(
    plugin_id: &str,
    plugin_name: &str,
    tab_title: &str,
) -> DormantPluginViewModel {
    DormantPluginViewModel {
        plugin_id: plugin_id.to_string(),
        plugin_name: plugin_name.to_string(),
        tab_title: tab_title.to_string(),
        heading: "⏸ Dormant Tab",
        headline: format!("Plugin \"{plugin_name}\" ({plugin_id}) is currently disabled"),
        subtitle: format!(
            "\"{tab_title}\" is preserved in your tab tree and will resume as soon as the plugin is re-enabled."
        ),
        enable_label: "Enable Plugin",
        manage_label: "Manage Plugins",
        manage_section: "plugins",
    }
}

/// Toolkit-free view model for an unclaimed external URL fallback tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnclaimedUrlViewModel {
    pub url: String,
    pub has_explicit_fallback: bool,
    pub show_manage_plugins: bool,
    pub heading: &'static str,
    pub headline: String,
    pub hint: &'static str,
    pub open_fallback_label: &'static str,
    pub configure_fallback_label: &'static str,
    pub privacy_section: &'static str,
    pub manage_plugins_label: &'static str,
    pub plugins_section: &'static str,
}

pub fn project_unclaimed_url_model(
    url: &str,
    has_explicit_fallback: bool,
    is_standalone: bool,
) -> UnclaimedUrlViewModel {
    UnclaimedUrlViewModel {
        url: url.to_string(),
        has_explicit_fallback,
        show_manage_plugins: !is_standalone,
        heading: "Unclaimed External Link",
        headline: format!("No enabled plugin claims: {url}"),
        hint: "Configure an explicit fallback browser command in Settings to open unclaimed links safely without OS default-browser loops.",
        open_fallback_label: "Open in Fallback Browser",
        configure_fallback_label: "Configure Fallback Browser",
        privacy_section: "privacy",
        manage_plugins_label: "Manage Plugins",
        plugins_section: "plugins",
    }
}

/// Button descriptor in a `Container` tab's mode-switcher bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContainerModeButtonModel {
    pub mode: ContainerViewMode,
    pub label: &'static str,
    pub is_selected: bool,
}

/// Toolkit-free view model for a `Container` tab's mode-switcher header bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerModeBarViewModel {
    pub container_id: TabId,
    pub configured_mode: ContainerViewMode,
    pub resolved_mode: ContainerViewMode,
    pub can_plugin_merge: bool,
    pub has_feed_items: bool,
    pub unprojected_tab_count: usize,
    pub buttons: Vec<ContainerModeButtonModel>,
    pub unprojected_note: Option<String>,
}

pub fn project_container_mode_bar(
    container_id: TabId,
    configured_mode: ContainerViewMode,
    can_plugin_merge: bool,
    has_feed_items: bool,
    unprojected_tab_count: usize,
) -> ContainerModeBarViewModel {
    let resolved_mode =
        resolve_container_view_mode(configured_mode, can_plugin_merge, has_feed_items);
    let mut buttons = Vec::with_capacity(4);
    buttons.push(ContainerModeButtonModel {
        mode: ContainerViewMode::Auto,
        label: "Auto",
        is_selected: configured_mode == ContainerViewMode::Auto,
    });
    if can_plugin_merge {
        buttons.push(ContainerModeButtonModel {
            mode: ContainerViewMode::PluginMerged,
            label: "Merged Stream",
            is_selected: configured_mode == ContainerViewMode::PluginMerged,
        });
    }
    if has_feed_items || !can_plugin_merge {
        buttons.push(ContainerModeButtonModel {
            mode: ContainerViewMode::UnifiedFeed,
            label: "Unified Feed",
            is_selected: configured_mode == ContainerViewMode::UnifiedFeed,
        });
    }
    buttons.push(ContainerModeButtonModel {
        mode: ContainerViewMode::FolderOverview,
        label: "Folder Overview",
        is_selected: configured_mode == ContainerViewMode::FolderOverview,
    });

    let unprojected_note = (resolved_mode == ContainerViewMode::UnifiedFeed
        && unprojected_tab_count > 0)
        .then(|| format!("{unprojected_tab_count} child tab(s) have no feed items yet"));

    ContainerModeBarViewModel {
        container_id,
        configured_mode,
        resolved_mode,
        can_plugin_merge,
        has_feed_items,
        unprojected_tab_count,
        buttons,
        unprojected_note,
    }
}

/// Descendant row view model for a `Container`'s `FolderOverview` surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderOverviewChildModel {
    pub tab_id: TabId,
    pub depth: usize,
    pub is_container: bool,
    pub icon_id: scry_core::IconId,
    pub title: String,
    pub canonical_uri: Option<String>,
    pub badge: Option<SidebarBadgeModel>,
}

fn collect_descendant_ids_with_depth<R>(
    tab_tree: &TabTree<R>,
    parent_id: TabId,
    depth: usize,
    out: &mut Vec<(TabId, usize)>,
) {
    if let Some(node) = tab_tree.nodes.get(&parent_id) {
        for &child_id in &node.children {
            out.push((child_id, depth));
            collect_descendant_ids_with_depth(tab_tree, child_id, depth + 1, out);
        }
    }
}

/// Projects all recursive descendants of `container_id` into [`FolderOverviewChildModel`] rows.
pub fn project_folder_overview_rows<R: RouteMeta>(
    tab_tree: &TabTree<R>,
    container_id: TabId,
) -> Vec<FolderOverviewChildModel> {
    let mut ids = Vec::new();
    collect_descendant_ids_with_depth(tab_tree, container_id, 0, &mut ids);
    let mut rows = Vec::with_capacity(ids.len());
    for (child_id, depth) in ids {
        let Some(node) = tab_tree.nodes.get(&child_id) else {
            continue;
        };
        let icon_id = match &node.kind {
            ShellTabKind::Container => scry_core::IconId::Folder,
            ShellTabKind::Blank | ShellTabKind::View(_) => scry_core::IconId::FileLines,
        };
        rows.push(FolderOverviewChildModel {
            tab_id: child_id,
            depth,
            is_container: matches!(node.kind, ShellTabKind::Container),
            icon_id,
            title: node.title.clone(),
            canonical_uri: node.kind.canonical_uri(),
            badge: project_node_badge_model(&node.badge),
        });
    }
    rows
}

/// Complete toolkit-free projection for an active `Container` tab surface.
#[derive(Debug, Clone, PartialEq)]
pub struct ContainerSurfaceViewModel {
    pub container_id: TabId,
    pub folder_title: String,
    pub is_private: bool,
    pub mode_bar: ContainerModeBarViewModel,
    pub merge_plugin_id: Option<&'static str>,
    pub feed_items: Vec<FeedItem>,
    pub collapsed_stub_reasons: std::collections::HashMap<u64, String>,
    pub filter_query: String,
    pub newest_first: bool,
    pub media_only: bool,
    pub selected_count: usize,
    pub selected_only: bool,
    pub card_width_mode: scry_core::CardWidthMode,
    pub max_card_width: f32,
    pub child_tab_count: usize,
}
