use dioxus::prelude::*;
use crate::components::board_view::BoardView;
use crate::components::container_merged_view::ContainerMergedView;
use crate::components::thread_view::ThreadView;
use crate::model::settings::AppSettings;
use crate::model::tab::{TabId, TabKind, TabNode, TabTree};

#[component]
pub fn ContentArea(
    mut tree: Signal<TabTree>,
    settings: Signal<AppSettings>,
    on_new_container: EventHandler<Option<TabId>>,
    on_new_tab: EventHandler<Option<TabId>>,
) -> Element {
    let mut visited_tabs = use_signal(Vec::<TabId>::new);
    let active_id = tree.read().active_tab_id;

    // Track active tab in visited list so only opened tabs are mounted
    if let Some(id) = active_id
        && !visited_tabs.read().contains(&id)
    {
        visited_tabs.write().push(id);
    }

    // Clean up closed tabs from visited list
    let existing_ids: Vec<TabId> = tree.read().nodes.keys().copied().collect();
    if visited_tabs.read().iter().any(|id| !existing_ids.contains(id)) {
        visited_tabs.write().retain(|id| existing_ids.contains(id));
    }

    let mut last_active = use_signal(|| None::<TabId>);
    if *last_active.read() != active_id {
        last_active.set(active_id);
        let _ = document::eval("setTimeout(() => { if (window.__rschan_focus_content) window.__rschan_focus_content(); }, 15);");
    }

    rsx! {
        main {
            class: "content-area",
            if visited_tabs.read().is_empty() {
                EmptyAppState {
                    on_new_container: on_new_container,
                    on_new_tab: on_new_tab,
                }
            } else {
                for &tab_id in visited_tabs.read().iter() {
                    if let Some(node) = tree.read().get_node(tab_id).cloned() {
                        {
                            let is_active = Some(tab_id) == active_id;
                            let pane_class = if is_active {
                                "tab-pane-container is-active"
                            } else {
                                "tab-pane-container is-inactive"
                            };

                            rsx! {
                                div {
                                    key: "{node.id}",
                                    class: "{pane_class}",
                                    if node.is_container() {
                                        {
                                            let child_threads = tree.read().collect_child_threads(node.id);
                                            if child_threads.is_empty() {
                                                rsx! {
                                                    ContainerDashboard {
                                                        node: node.clone(),
                                                        tree: tree,
                                                        on_new_tab: on_new_tab,
                                                        on_new_container: on_new_container,
                                                    }
                                                }
                                            } else {
                                                rsx! {
                                                    ContainerMergedView {
                                                        container_id: node.id,
                                                        container_title: node.title.clone(),
                                                        child_threads: child_threads,
                                                        tree: tree,
                                                        settings: settings,
                                                        on_new_tab: on_new_tab,
                                                        on_new_container: on_new_container,
                                                    }
                                                }
                                            }
                                        }
                                    } else if let TabKind::Board { board_code, page, site } = &node.kind {
                                        BoardView {
                                            board_code: board_code.clone(),
                                            page: *page,
                                            site: site.clone(),
                                            tree: tree,
                                            tab_id: node.id,
                                            settings: settings,
                                        }
                                    } else if let TabKind::Thread { board_code, thread_no, site, .. } = &node.kind {
                                        ThreadView {
                                            board_code: board_code.clone(),
                                            thread_no: *thread_no,
                                            site: site.clone(),
                                            tree: tree,
                                            tab_id: node.id,
                                            settings: settings,
                                        }
                                    } else {
                                        TabContentView {
                                            node: node.clone(),
                                            tree: tree,
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn ContainerDashboard(
    node: TabNode,
    mut tree: Signal<TabTree>,
    on_new_tab: EventHandler<Option<TabId>>,
    on_new_container: EventHandler<Option<TabId>>,
) -> Element {
    let node_id = node.id;
    let node_title_display = node.title.clone();
    let node_title_subheading = node.title.clone();
    let is_empty = node.children.is_empty();
    let mut is_renaming = use_signal(|| false);
    let mut rename_title = use_signal(|| node.title.clone());

    // Gather children nodes
    let children_nodes: Vec<TabNode> = {
        let tree_ref = tree.read();
        node.children
            .iter()
            .filter_map(|&cid| tree_ref.get_node(cid).cloned())
            .collect()
    };

    let popular_boards = vec![
        ("g", "Technology", "💻"),
        ("v", "Video Games", "🎮"),
        ("a", "Anime & Manga", "🎭"),
        ("pol", "Politically Incorrect", "📰"),
        ("sci", "Science & Math", "🔬"),
        ("b", "Random", "🎲"),
        ("ck", "Food & Cooking", "🍳"),
        ("mu", "Music", "🎵"),
    ];

    rsx! {
        div {
            class: "container-dashboard",

            // Container Header Card
            div {
                class: "dashboard-hero",
                div {
                    class: "hero-badge-row",
                    span { class: "badge badge-primary", "Container Tab (Parent Group)" }
                    if is_empty {
                        span { class: "badge badge-warning", "Empty Container" }
                    } else {
                        span { class: "badge badge-info", "{children_nodes.len()} tabs inside" }
                    }
                }

                div {
                    class: "hero-title-row",
                    span { class: "hero-icon", "📁" }
                    if *is_renaming.read() {
                        div {
                            class: "hero-rename-group",
                            input {
                                class: "hero-rename-input",
                                value: "{rename_title}",
                                oninput: move |e| rename_title.set(e.value()),
                                onkeydown: move |e| {
                                    e.stop_propagation();
                                    if e.key() == Key::Enter {
                                        e.prevent_default();
                                        let title = rename_title.read().trim().to_string();
                                        if !title.is_empty() {
                                            tree.write().rename_tab(node_id, title);
                                        }
                                        is_renaming.set(false);
                                    } else if e.key() == Key::Escape {
                                        e.prevent_default();
                                        is_renaming.set(false);
                                    }
                                }
                            }
                            button {
                                class: "btn btn-primary btn-sm",
                                onclick: move |_| {
                                    let title = rename_title.read().trim().to_string();
                                    if !title.is_empty() {
                                        tree.write().rename_tab(node_id, title);
                                    }
                                    is_renaming.set(false);
                                },
                                "Save"
                            }
                            button {
                                class: "btn btn-secondary btn-sm",
                                onclick: move |_| is_renaming.set(false),
                                "Cancel"
                            }
                        }
                    } else {
                        h1 {
                            class: "hero-title",
                            "{node_title_display}"
                        }
                        button {
                            class: "btn-icon-subtle",
                            title: "Rename this container",
                            onclick: move |_| {
                                rename_title.set(node_title_display.clone());
                                is_renaming.set(true);
                            },
                            "✎ Rename"
                        }
                    }
                }

                p {
                    class: "hero-description",
                    if is_empty {
                        "This is an empty container/parent tab. Containers allow you to group related boards, catalogs, and threads into a collapsible tree structure."
                    } else {
                        "Container tabs keep your workspace organized by grouping related boards, catalogs, and threads together."
                    }
                }

                // Quick Action Buttons
                div {
                    class: "hero-actions",
                    button {
                        class: "btn btn-primary",
                        onclick: move |_| on_new_tab.call(Some(node_id)),
                        span { class: "btn-icon", "+" }
                        " Add Child Tab"
                    }
                    button {
                        class: "btn btn-secondary",
                        onclick: move |_| on_new_container.call(Some(node_id)),
                        span { class: "btn-icon", "📁+" }
                        " Add Nested Container"
                    }
                    button {
                        class: "btn btn-outline-danger",
                        onclick: move |_| {
                            tree.write().remove_tab(node_id);
                        },
                        "Close Container"
                    }
                }
            }

            // Quick Add Boards Section
            div {
                class: "dashboard-section",
                h3 { class: "section-heading", "Quick Open Boards in this Container" }
                p { class: "section-subheading", "Click a board to immediately add it as a child tab inside '{node_title_subheading}':" }
                div {
                    class: "quick-board-grid",
                    for (board_code, board_name, board_emoji) in popular_boards {
                        div {
                            class: "quick-board-card",
                            onclick: move |_| {
                                tree.write().add_tab(
                                    Some(node_id),
                                    format!("/{}/ - {}", board_code, board_name),
                                    TabKind::board(board_code, "4chan.org"),
                                );
                            },
                            span { class: "card-emoji", "{board_emoji}" }
                            div {
                                class: "card-info",
                                span { class: "card-code", "/{board_code}/" }
                                span { class: "card-name", "{board_name}" }
                            }
                            span { class: "card-add-icon", "+" }
                        }
                    }
                }
            }

            // Children Tabs Listing
            if !children_nodes.is_empty() {
                div {
                    class: "dashboard-section",
                    h3 { class: "section-heading", "Tabs in this Container ({children_nodes.len()})" }
                    div {
                        class: "children-grid",
                        for child in children_nodes {
                            div {
                                class: "child-tab-card",
                                onclick: move |_| tree.write().select_tab(child.id),
                                div {
                                    class: "card-header-line",
                                    span { class: "child-icon", "{child.kind.default_icon()}" }
                                    span { class: "child-type-badge", "{child.kind.display_type()}" }
                                }
                                span { class: "child-tab-title", "{child.title}" }
                                div {
                                    class: "child-tab-footer",
                                    span { class: "child-open-hint", "Click to open →" }
                                    button {
                                        class: "btn-icon-subtle btn-sm",
                                        title: "Close this tab",
                                        onclick: move |e| {
                                            e.stop_propagation();
                                            tree.write().remove_tab(child.id);
                                        },
                                        "×"
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn TabContentView(node: TabNode, mut tree: Signal<TabTree>) -> Element {
    let node_id = node.id;
    let icon = node.kind.default_icon();
    let type_name = node.kind.display_type();

    let details_desc = match &node.kind {
        TabKind::Blank => {
            "Empty tab - enter a board code (e.g. /g/) or thread URL in the address bar above".to_string()
        }
        TabKind::Board { board_code, page, site } => {
            format!("Viewing board /{}/ (Page {}) on {}", board_code, page, site)
        }
        TabKind::Thread { board_code, thread_no, site, .. } => {
            format!("Viewing thread #{} on /{}/ ({})", thread_no, board_code, site)
        }
        TabKind::Catalog { board_code, site } => {
            format!("Viewing catalog for /{}/ on {}", board_code, site)
        }
        TabKind::Custom { url, .. } => {
            format!("Custom URL: {}", url)
        }
        TabKind::Container => "Container Tab".to_string(),
    };

    rsx! {
        div {
            class: "tab-content-view",
            div {
                class: "content-header-banner",
                div {
                    class: "content-header-left",
                    span { class: "content-header-icon", "{icon}" }
                    div {
                        class: "content-header-text",
                        div {
                            class: "content-badge-row",
                            span { class: "badge badge-primary", "{type_name}" }
                            span { class: "badge badge-neutral", "Tab ID #{node.id}" }
                        }
                        h1 { class: "content-title", "{node.title}" }
                        p { class: "content-subtitle", "{details_desc}" }
                    }
                }
                div {
                    class: "content-header-actions",
                    button {
                        class: "btn btn-secondary btn-sm",
                        onclick: move |_| {
                            // Milestone 1 refresh
                        },
                        "🔄 Refresh"
                    }
                    button {
                        class: "btn btn-outline-danger btn-sm",
                        onclick: move |_| {
                            tree.write().remove_tab(node_id);
                        },
                        "Close Tab"
                    }
                }
            }

            // Milestone 1 Tab Info & Roadmap Box
            div {
                class: "milestone-preview-card",
                div {
                    class: "milestone-badge",
                    "✅ Milestone 1 Complete"
                }
                h2 { "Dioxus UI & Tree Style Tab Structure Ready" }
                p {
                    "This tab is active within the tree-style tab sidebar on the left and linked to the top navigation bar. "
                    "You can nest tabs inside containers, collapse and expand branches, navigate with keyboard shortcuts, and organize boards."
                }
                div {
                    class: "milestone-next-box",
                    strong { "Next Phase (Milestone 2): " }
                    "API thread parsing from https://github.com/4chan/4chan-API will load real threads, posts, images, and catalog views directly into this content pane."
                }
            }
        }
    }
}

#[component]
fn EmptyAppState(
    on_new_container: EventHandler<Option<TabId>>,
    on_new_tab: EventHandler<Option<TabId>>,
) -> Element {
    rsx! {
        div {
            class: "empty-app-state",
            div { class: "empty-icon", "🍀" }
            h1 { "Welcome to rschan" }
            p { "A high-performance desktop imageboard client with Tree Style Tabs built in Rust and Dioxus." }
            div {
                class: "empty-actions",
                button {
                    class: "btn btn-primary",
                    onclick: move |_| on_new_container.call(None),
                    span { class: "btn-icon", "📁+" }
                    " Create Container Tab"
                }
                button {
                    class: "btn btn-secondary",
                    onclick: move |_| on_new_tab.call(None),
                    span { class: "btn-icon", "+" }
                    " Open New Tab"
                }
            }
        }
    }
}
