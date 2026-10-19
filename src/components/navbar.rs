use dioxus::prelude::*;
use crate::model::tab::{TabId, TabKind, TabTree};

#[derive(Clone, PartialEq)]
struct BreadcrumbItem {
    id: TabId,
    title: String,
    icon: &'static str,
}

#[component]
pub fn Navbar(
    mut tree: Signal<TabTree>,
    on_new_container: EventHandler<Option<TabId>>,
    on_new_tab: EventHandler<Option<TabId>>,
    on_open_settings: EventHandler<()>,
    mut sidebar_collapsed: Signal<bool>,
) -> Element {
    let mut address_input = use_signal(String::new);

    // Generate breadcrumbs for the active tab
    let breadcrumbs: Vec<BreadcrumbItem> = {
        let tree_ref = tree.read();
        if let Some(active_id) = tree_ref.active_tab_id {
            let path_ids = tree_ref.get_path(active_id);
            path_ids
                .into_iter()
                .filter_map(|id| {
                    tree_ref.get_node(id).map(|node| BreadcrumbItem {
                        id: node.id,
                        title: node.title.clone(),
                        icon: node.kind.default_icon(),
                    })
                })
                .collect()
        } else {
            Vec::new()
        }
    };

    let popular_boards = vec!["g", "v", "a", "pol", "b", "sci", "ck", "mu"];

    rsx! {
        header {
            class: "navbar",

            // Left Section: Toggle Sidebar & Navigation History
            div {
                class: "navbar-left",
                button {
                    class: "btn-icon-nav",
                    title: if *sidebar_collapsed.read() { "Show Sidebar (Ctrl+B)" } else { "Hide Sidebar (Ctrl+B)" },
                    onclick: move |_| {
                        let current = *sidebar_collapsed.read();
                        sidebar_collapsed.set(!current);
                    },
                    span { class: "nav-symbol", "☰" }
                }

                div {
                    class: "navbar-history-group",
                    button {
                        class: "btn-icon-nav",
                        title: "Go to previous tab (ArrowUp / Ctrl+PageUp)",
                        onclick: move |_| tree.write().select_prev(),
                        "◀"
                    }
                    button {
                        class: "btn-icon-nav",
                        title: "Go to next tab (ArrowDown / Ctrl+PageDown)",
                        onclick: move |_| tree.write().select_next(),
                        "▶"
                    }
                    button {
                        class: "btn-icon-nav",
                        title: "Refresh active tab (Ctrl+R)",
                        onclick: move |_| {
                            // Milestone 1 refresh trigger
                        },
                        "🔄"
                    }
                }

                // Breadcrumbs trail
                div {
                    class: "navbar-breadcrumbs",
                    {
                        breadcrumbs.iter().enumerate().map(|(i, crumb)| {
                            let crumb_id = crumb.id;
                            let crumb_title = crumb.title.clone();
                            let crumb_icon = crumb.icon;
                            rsx! {
                                if i > 0 {
                                    span { class: "crumb-separator", "›" }
                                }
                                button {
                                    class: "crumb-item",
                                    onclick: move |_| tree.write().select_tab(crumb_id),
                                    span { class: "crumb-icon", "{crumb_icon}" }
                                    span { class: "crumb-label", "{crumb_title}" }
                                }
                            }
                        })
                    }
                }
            }

            // Center Section: Address / Board search bar with quick pills
            div {
                class: "navbar-center",
                div {
                    class: "address-bar-container",
                    span { class: "address-protocol", "chan://" }
                    input {
                        class: "address-input",
                        placeholder: "Enter board code e.g. /g/ or thread URL...",
                        value: "{address_input}",
                        oninput: move |e| address_input.set(e.value()),
                        onkeydown: move |e| {
                            if e.key() == Key::Enter {
                                let raw = address_input.read().trim().to_string();
                                if !raw.is_empty() {
                                    let clean_board = raw.trim_matches('/').to_lowercase();
                                    let title = format!("/{}/ - Board", clean_board);
                                    let active_tab = tree.read().get_active_tab().cloned();

                                    if let Some(active) = active_tab && matches!(active.kind, TabKind::Blank) {
                                        if let Some(node) = tree.write().get_node_mut(active.id) {
                                            node.title = title;
                                            node.kind = TabKind::Board {
                                                board_code: clean_board,
                                                site: "4chan.org".to_string(),
                                            };
                                        }
                                    } else {
                                        let active_is_container = tree.read().get_active_tab().map(|t| t.is_container()).unwrap_or(false);
                                        let parent_id = if active_is_container {
                                            tree.read().active_tab_id
                                        } else {
                                            None
                                        };
                                        tree.write().add_tab(
                                            parent_id,
                                            title,
                                            TabKind::Board {
                                                board_code: clean_board,
                                                site: "4chan.org".to_string(),
                                            },
                                        );
                                    }
                                    address_input.set(String::new());
                                }
                            }
                        },
                    }
                    button {
                        class: "address-submit-btn",
                        title: "Navigate to board / thread",
                        onclick: move |_| {
                            let raw = address_input.read().trim().to_string();
                            if !raw.is_empty() {
                                let clean_board = raw.trim_matches('/').to_lowercase();
                                let title = format!("/{}/ - Board", clean_board);
                                let active_tab = tree.read().get_active_tab().cloned();

                                if let Some(active) = active_tab && matches!(active.kind, TabKind::Blank) {
                                    if let Some(node) = tree.write().get_node_mut(active.id) {
                                        node.title = title;
                                        node.kind = TabKind::Board {
                                            board_code: clean_board,
                                            site: "4chan.org".to_string(),
                                        };
                                    }
                                } else {
                                    let active_is_container = tree.read().get_active_tab().map(|t| t.is_container()).unwrap_or(false);
                                    let parent_id = if active_is_container {
                                        tree.read().active_tab_id
                                    } else {
                                        None
                                    };
                                    tree.write().add_tab(
                                        parent_id,
                                        title,
                                        TabKind::Board {
                                            board_code: clean_board,
                                            site: "4chan.org".to_string(),
                                        },
                                    );
                                }
                                address_input.set(String::new());
                            }
                        },
                        "Go"
                    }
                }

                // Quick board shortcut pills
                div {
                    class: "quick-board-pills",
                    for board in popular_boards {
                        button {
                            class: "board-pill",
                            title: "Open /{board}/ board",
                            onclick: move |_| {
                                let active_tab = tree.read().get_active_tab().cloned();
                                if let Some(active) = active_tab && matches!(active.kind, TabKind::Blank) {
                                    if let Some(node) = tree.write().get_node_mut(active.id) {
                                        node.title = format!("/{}/ - Board", board);
                                        node.kind = TabKind::Board {
                                            board_code: board.to_string(),
                                            site: "4chan.org".to_string(),
                                        };
                                    }
                                } else {
                                    let active_is_container = tree.read().get_active_tab().map(|t| t.is_container()).unwrap_or(false);
                                    let parent_id = if active_is_container {
                                        tree.read().active_tab_id
                                    } else {
                                        None
                                    };
                                    tree.write().add_tab(
                                        parent_id,
                                        format!("/{}/ - Board", board),
                                        TabKind::Board {
                                            board_code: board.to_string(),
                                            site: "4chan.org".to_string(),
                                        },
                                    );
                                }
                            },
                            "/{board}/"
                        }
                    }
                }
            }

            // Right Section: Action buttons & Settings
            div {
                class: "navbar-right",
                button {
                    class: "btn btn-primary btn-sm",
                    title: "Add empty container/parent tab (Milestone 1)",
                    onclick: move |_| on_new_container.call(None),
                    span { class: "btn-icon", "📁+" }
                    " Container"
                }
                button {
                    class: "btn btn-secondary btn-sm",
                    title: "Add new tab",
                    onclick: move |_| on_new_tab.call(None),
                    span { class: "btn-icon", "+" }
                    " Tab"
                }
                button {
                    class: "btn-icon-nav",
                    title: "Application Settings (Storage directory, API endpoints)",
                    onclick: move |_| on_open_settings.call(()),
                    "⚙"
                }
            }
        }
    }
}
