use dioxus::html::input_data::MouseButton;
use dioxus::prelude::*;
use crate::model::tab::{FlatTabItem, TabId, TabTree};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropPosition {
    Before,
    Into,
    After,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DragState {
    pub dragged_id: TabId,
    pub start_x: f64,
    pub start_y: f64,
    pub is_dragging: bool,
}

#[component]
pub fn Sidebar(
    mut tree: Signal<TabTree>,
    on_new_container: EventHandler<Option<TabId>>,
    on_new_tab: EventHandler<Option<TabId>>,
    mut renaming_tab: Signal<Option<(TabId, String)>>,
) -> Element {
    let visible_tabs = tree.read().flatten_visible();
    let total_tabs = tree.read().nodes.len();
    let container_count = tree
        .read()
        .nodes
        .values()
        .filter(|n| n.is_container())
        .count();

    let mut drag_state = use_signal(|| None::<DragState>);
    let mut drop_target = use_signal(|| None::<(TabId, DropPosition)>);

    let is_active_dragging = drag_state.read().as_ref().map(|s| s.is_dragging).unwrap_or(false);

    rsx! {
        aside {
            class: format!("sidebar {}", if is_active_dragging { "is-sidebar-dragging" } else { "" }),
            onmouseleave: move |_| {
                drag_state.set(None);
                drop_target.set(None);
            },
            onmouseup: move |_| {
                drag_state.set(None);
                drop_target.set(None);
            },

            // Header with App Title and Action Buttons
            div {
                class: "sidebar-header",
                div {
                    class: "sidebar-brand",
                    span { class: "brand-logo", "🍀" }
                    span { class: "brand-name", "rschan" }
                    span { class: "badge-version", "v0.1.0" }
                }
                div {
                    class: "sidebar-actions",
                    button {
                        class: "btn btn-primary btn-sm",
                        title: "Add empty container/parent tab (Milestone 1)",
                        onclick: move |_| on_new_container.call(None),
                        span { class: "btn-icon", "📁+" }
                        " Container"
                    }
                    button {
                        class: "btn btn-secondary btn-sm",
                        title: "Add new tab at root",
                        onclick: move |_| on_new_tab.call(None),
                        span { class: "btn-icon", "+" }
                        " Tab"
                    }
                }
            }

            // Tree Section Header
            div {
                class: "sidebar-tree-header",
                span { class: "tree-header-title", "TREE STYLE TABS" }
                div {
                    class: "tree-header-stats",
                    span { "{total_tabs} tabs" }
                }
            }

            // Tabs List
            div {
                class: "sidebar-tabs-list",
                onmousemove: move |e: MouseEvent| {
                    let Some(state) = *drag_state.peek() else { return; };
                    let coords = e.client_coordinates();
                    let dx = coords.x - state.start_x;
                    let dy = coords.y - state.start_y;
                    if !state.is_dragging && (dx * dx + dy * dy > 16.0) {
                        let mut s = state;
                        s.is_dragging = true;
                        drag_state.set(Some(s));
                    }
                },
                if visible_tabs.is_empty() {
                    div {
                        class: "sidebar-empty-state",
                        p { "No tabs open" }
                        button {
                            class: "btn btn-sm btn-outline",
                            onclick: move |_| on_new_container.call(None),
                            "+ Create Container"
                        }
                    }
                } else {
                    for tab in visible_tabs {
                        TabRow {
                            key: "{tab.id}",
                            tab: tab.clone(),
                            tree: tree,
                            on_new_container: on_new_container,
                            on_new_tab: on_new_tab,
                            renaming_tab: renaming_tab,
                            drag_state: drag_state,
                            drop_target: drop_target,
                        }
                    }

                    // Bottom drop target area when dragging tabs
                    if is_active_dragging {
                        div {
                            class: "sidebar-drop-bottom",
                            onmouseenter: move |_| {
                                drop_target.set(None);
                            },
                            onmouseup: move |_| {
                                if let Some(state) = *drag_state.read()
                                    && state.is_dragging
                                {
                                    tree.write().move_to_root_end(state.dragged_id);
                                }
                                drag_state.set(None);
                                drop_target.set(None);
                            },
                            span { class: "drop-bottom-label", "Drop here to move tree to root end" }
                        }
                    }
                }
            }

            // Sidebar Footer
            div {
                class: "sidebar-footer",
                div {
                    class: "sidebar-summary",
                    span { "{container_count} containers • {total_tabs} tabs" }
                }
                div {
                    class: "sidebar-footer-buttons",
                    button {
                        class: "btn-icon-subtle",
                        title: "Collapse all containers",
                        onclick: move |_| {
                            let mut tree_mut = tree.write();
                            let ids: Vec<TabId> = tree_mut.nodes.iter()
                                .filter(|(_, n)| n.is_container())
                                .map(|(&id, _)| id)
                                .collect();
                            for id in ids {
                                tree_mut.set_collapsed(id, true);
                            }
                        },
                        "▸ Collapse All"
                    }
                    button {
                        class: "btn-icon-subtle",
                        title: "Expand all containers",
                        onclick: move |_| {
                            let mut tree_mut = tree.write();
                            let ids: Vec<TabId> = tree_mut.nodes.iter()
                                .filter(|(_, n)| n.is_container())
                                .map(|(&id, _)| id)
                                .collect();
                            for id in ids {
                                tree_mut.set_collapsed(id, false);
                            }
                        },
                        "▾ Expand All"
                    }
                }
            }
        }
    }
}

#[component]
fn TabRow(
    tab: FlatTabItem,
    mut tree: Signal<TabTree>,
    on_new_container: EventHandler<Option<TabId>>,
    on_new_tab: EventHandler<Option<TabId>>,
    mut renaming_tab: Signal<Option<(TabId, String)>>,
    mut drag_state: Signal<Option<DragState>>,
    mut drop_target: Signal<Option<(TabId, DropPosition)>>,
) -> Element {
    let tab_id = tab.id;
    let is_active = tab.is_active;
    let is_container = tab.is_container;
    let depth = tab.depth;
    let indent_px = depth * 16 + 8;

    let is_renaming = renaming_tab.read().as_ref().map(|(id, _)| *id == tab_id).unwrap_or(false);

    let is_direct_drag = match *drag_state.read() {
        Some(s) => s.is_dragging && s.dragged_id == tab_id,
        None => false,
    };
    let is_descendant_drag = match *drag_state.read() {
        Some(s) => s.is_dragging && tree.read().is_descendant(s.dragged_id, tab_id),
        None => false,
    };
    let descendant_count = if is_direct_drag {
        tree.read().count_descendants(tab_id)
    } else {
        0
    };

    let current_drop = match *drop_target.read() {
        Some((id, pos)) if id == tab_id => Some(pos),
        _ => None,
    };

    let can_indent = tree.read().can_increase_indent(tab_id);
    let can_outdent = tree.read().can_decrease_indent(tab_id);
    let can_move_up = tree.read().can_move_up(tab_id);
    let can_move_down = tree.read().can_move_down(tab_id);

    let title_for_dblclick = tab.title.clone();
    let title_for_rename_btn = tab.title.clone();

    let drop_class = match current_drop {
        Some(DropPosition::Into) => "drop-target-into",
        Some(DropPosition::Before) => "drop-target-before",
        Some(DropPosition::After) => "drop-target-after",
        None => "",
    };

    let display_unread = if is_container && tab.is_collapsed {
        tab.total_unread_count
    } else {
        tab.unread_count
    };

    let drag_class = if is_direct_drag {
        "is-dragging is-drag-root"
    } else if is_descendant_drag {
        "is-dragging is-drag-child"
    } else {
        ""
    };

    let row_class = format!(
        "tab-row {} {} {} {} {}",
        if is_active { "active" } else { "" },
        if is_container { "is-container" } else { "is-leaf" },
        if depth > 0 { "is-child" } else { "is-root" },
        drag_class,
        drop_class
    );

    rsx! {
        div {
            class: "{row_class}",
            style: "padding-left: {indent_px}px;",
            onmousedown: move |e: MouseEvent| {
                if !is_renaming && e.trigger_button() == Some(MouseButton::Primary) {
                    let coords = e.client_coordinates();
                    drag_state.set(Some(DragState {
                        dragged_id: tab_id,
                        start_x: coords.x,
                        start_y: coords.y,
                        is_dragging: false,
                    }));
                }
            },
            onmousemove: move |e: MouseEvent| {
                let Some(state) = *drag_state.peek() else { return; };
                let coords = e.client_coordinates();
                let dx = coords.x - state.start_x;
                let dy = coords.y - state.start_y;

                if !state.is_dragging {
                    if dx * dx + dy * dy > 16.0 {
                        let mut s = state;
                        s.is_dragging = true;
                        drag_state.set(Some(s));
                    } else {
                        return;
                    }
                }

                let drag_id = state.dragged_id;
                // Disallow dropping onto itself or any of its own descendants
                if drag_id == tab_id || tree.read().is_descendant(drag_id, tab_id) {
                    return;
                }

                let y = e.element_coordinates().y;
                let pos = if y < 9.0 {
                    DropPosition::Before
                } else if y > 23.0 {
                    DropPosition::After
                } else {
                    DropPosition::Into
                };

                if *drop_target.peek() != Some((tab_id, pos)) {
                    drop_target.set(Some((tab_id, pos)));
                }
            },
            onmouseup: move |e: MouseEvent| {
                e.stop_propagation();
                if let Some(state) = *drag_state.read() {
                    if state.is_dragging {
                        let drag_id = state.dragged_id;
                        if drag_id != tab_id && !tree.read().is_descendant(drag_id, tab_id) {
                            let pos = match *drop_target.read() {
                                Some((target_id, p)) if target_id == tab_id => p,
                                _ => {
                                    let y = e.element_coordinates().y;
                                    if y < 9.0 {
                                        DropPosition::Before
                                    } else if y > 23.0 {
                                        DropPosition::After
                                    } else {
                                        DropPosition::Into
                                    }
                                }
                            };

                            match pos {
                                DropPosition::Into => {
                                    tree.write().drop_into(drag_id, tab_id);
                                }
                                DropPosition::Before => {
                                    tree.write().drop_before(drag_id, tab_id);
                                }
                                DropPosition::After => {
                                    tree.write().drop_after(drag_id, tab_id);
                                }
                            }
                        }
                    } else if !is_renaming {
                        // Clicked without dragging: select tab
                        tree.write().select_tab(tab_id);
                    }
                }
                drag_state.set(None);
                drop_target.set(None);
            },

            // Visual Drop Indicator Line Before (Sibling)
            if current_drop == Some(DropPosition::Before) {
                div {
                    class: "drop-line drop-line-before",
                    span { class: "drop-line-circle" }
                }
            }

            // Visual Drop Indicator Line After (Sibling)
            if current_drop == Some(DropPosition::After) {
                div {
                    class: "drop-line drop-line-after",
                    span { class: "drop-line-circle" }
                }
            }

            // Tree guide indicator for nested items
            if depth > 0 {
                span { class: "tree-guide-indent" }
            }

            // Expand/collapse chevron
            if tab.has_children || is_container {
                button {
                    class: "chevron-toggle",
                    title: if tab.is_collapsed { "Expand" } else { "Collapse" },
                    onclick: move |e| {
                        e.stop_propagation();
                        tree.write().toggle_collapse(tab_id);
                    },
                    if tab.is_collapsed { "▸" } else { "▾" }
                }
            } else {
                span { class: "chevron-placeholder" }
            }

            // Drag Handle Icon
            span {
                class: "drag-handle",
                title: "Drag to reorder (drop on top for child, between for sibling)",
                "⠿"
            }

            // Tab Icon
            span {
                class: "tab-icon",
                "{tab.kind.default_icon()}"
            }

            // Tab Title / Rename input
            div {
                class: "tab-title-container",
                if is_renaming {
                    {
                        let current_rename_value = renaming_tab.read().as_ref()
                            .filter(|(id, _)| *id == tab_id)
                            .map(|(_, val)| val.clone())
                            .unwrap_or_else(|| tab.title.clone());
                        rsx! {
                            input {
                                class: "tab-rename-input",
                                value: "{current_rename_value}",
                                autofocus: true,
                                onmounted: move |e| {
                                    spawn(async move {
                                        let _ = e.set_focus(true).await;
                                    });
                                    let _ = document::eval("let el = document.querySelector('.tab-rename-input'); if (el && el.select) el.select();");
                                },
                                onclick: move |e| e.stop_propagation(),
                                oninput: move |e| {
                                    renaming_tab.set(Some((tab_id, e.value())));
                                },
                                onblur: move |_| {
                                    if let Some((id, new_title)) = renaming_tab.read().clone()
                                        && id == tab_id
                                    {
                                        let trimmed = new_title.trim();
                                        if !trimmed.is_empty() {
                                            tree.write().rename_tab(tab_id, trimmed.to_string());
                                        }
                                    }
                                    renaming_tab.set(None);
                                },
                                onkeydown: move |e| {
                                    e.stop_propagation();
                                    if e.key() == Key::Enter {
                                        e.prevent_default();
                                        if let Some((_, new_title)) = renaming_tab.read().clone()
                                            && !new_title.trim().is_empty()
                                        {
                                            tree.write().rename_tab(tab_id, new_title.trim().to_string());
                                        }
                                        renaming_tab.set(None);
                                    } else if e.key() == Key::Escape {
                                        e.prevent_default();
                                        renaming_tab.set(None);
                                    }
                                },
                            }
                        }
                    }
                } else {
                    span {
                        class: "tab-title",
                        ondoubleclick: move |e| {
                            e.stop_propagation();
                            renaming_tab.set(Some((tab_id, title_for_dblclick.clone())));
                        },
                        "{tab.title}"
                    }
                }
            }

            // Drop inside indicator badge
            if current_drop == Some(DropPosition::Into) {
                span { class: "badge badge-drop-into", "↳ child" }
            }

            // Moving subtree badge when dragging a parent with children
            if is_direct_drag && descendant_count > 0 {
                span { class: "badge badge-moving-subtree", "📦 +{descendant_count} tabs" }
            }

            // Badges
            if is_container {
                if tab.children_count == 0 {
                    span { class: "badge badge-empty", "empty" }
                } else {
                    span { class: "badge badge-count", "{tab.children_count}" }
                }
            }

            // Unread replies badge for background tabs or collapsed containers
            if display_unread > 0 && !is_active {
                span {
                    class: "badge badge-unread",
                    "+{display_unread}"
                }
            }

            // Hover Action Buttons
            div {
                class: "tab-actions-hover",
                onclick: move |e| e.stop_propagation(),

                // Move up / down buttons
                if can_move_up {
                    button {
                        class: "btn-tab-action",
                        title: "Move tab up (Alt+Up, Ctrl+Shift+Up)",
                        onclick: move |_| {
                            tree.write().move_up(tab_id);
                        },
                        "▲"
                    }
                }
                if can_move_down {
                    button {
                        class: "btn-tab-action",
                        title: "Move tab down (Alt+Down, Ctrl+Shift+Down)",
                        onclick: move |_| {
                            tree.write().move_down(tab_id);
                        },
                        "▼"
                    }
                }

                // Indentation buttons
                if can_outdent {
                    button {
                        class: "btn-tab-action",
                        title: "Decrease indentation / move out (Shift+Tab, Alt+Left, Ctrl+[)",
                        onclick: move |_| {
                            tree.write().decrease_indent(tab_id);
                        },
                        "⇤"
                    }
                }
                if can_indent {
                    button {
                        class: "btn-tab-action",
                        title: "Increase indentation / nest under previous tab (Tab, Alt+Right, Ctrl+])",
                        onclick: move |_| {
                            tree.write().increase_indent(tab_id);
                        },
                        "⇥"
                    }
                }

                // Add child tab inside this container
                if is_container {
                    button {
                        class: "btn-tab-action",
                        title: "Add child tab under this container",
                        onclick: move |_| on_new_tab.call(Some(tab_id)),
                        "+"
                    }
                    button {
                        class: "btn-tab-action",
                        title: "Add nested container",
                        onclick: move |_| on_new_container.call(Some(tab_id)),
                        "📁"
                    }
                }

                // Rename button
                button {
                    class: "btn-tab-action",
                    title: "Rename tab (F2)",
                    onmousedown: move |e| e.stop_propagation(),
                    onmouseup: move |e| e.stop_propagation(),
                    onclick: move |e| {
                        e.stop_propagation();
                        renaming_tab.set(Some((tab_id, title_for_rename_btn.clone())));
                    },
                    "✎"
                }

                // Close button
                button {
                    class: "btn-tab-action btn-tab-close",
                    title: "Close tab (Ctrl+W)",
                    onclick: move |_| {
                        tree.write().remove_tab(tab_id);
                    },
                    "×"
                }
            }
        }
    }
}
