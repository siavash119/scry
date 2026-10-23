use dioxus::prelude::*;
use crate::components::search_bar::BottomSearchBar;
use crate::model::api::client::ChanClient;
use crate::model::api::endpoint::ChanSite;
use crate::model::api::index::{IndexPage, PageThread};
use crate::model::api::post::Post;
use crate::model::api::ApiError;
use crate::model::command::{AppCommand, CommandEvent};
use crate::model::settings::AppSettings;
use crate::model::tab::{TabId, TabKind, TabTree};

fn scroll_board_to_top() {
    let script = "if (window.__rschan_scroll_board_to_top) { window.__rschan_scroll_board_to_top(); } else { \
                  let pane = document.querySelector('.tab-pane-container.is-active') || document.querySelector('.board-view-container')?.closest('.tab-pane-container') || document.documentElement || window; \
                  if (pane && pane.scrollTo) pane.scrollTo({ top: 0, behavior: 'auto' }); \
                  else if (pane) pane.scrollTop = 0; \
                  if (window.scrollTo) window.scrollTo({ top: 0, behavior: 'auto' }); \
                  }";
    let _ = document::eval(script);
}

fn trigger_board_refresh(
    mut is_refreshing: Signal<bool>,
    mut focused_thread_idx: Signal<usize>,
    board_code: String,
    current_page: u32,
    storage_dir: std::path::PathBuf,
    mut board_index: Signal<Option<Result<IndexPage, ApiError>>>,
    is_active: bool,
) {
    if *is_refreshing.read() {
        return;
    }
    is_refreshing.set(true);
    if is_active {
        focused_thread_idx.set(0);
        scroll_board_to_top();
    }

    spawn(async move {
        let site_config = ChanSite::four_chan();
        let client = ChanClient::new(site_config);
        let res = client.refresh_index_page(&board_code, current_page, Some(&storage_dir)).await;
        board_index.set(Some(res));
        is_refreshing.set(false);
        if is_active {
            scroll_board_to_top();
        }
    });
}

#[component]
pub fn BoardView(
    board_code: String,
    page: u32,
    site: String,
    mut tree: Signal<TabTree>,
    tab_id: TabId,
    settings: Signal<AppSettings>,
) -> Element {
    let mut current_page = use_signal(|| page);
    let mut search_filter = use_signal(String::new);
    let mut is_search_open = use_signal(|| false);
    let search_query = use_signal(String::new);
    let active_match_idx = use_signal(|| None::<usize>);
    let mut expanded_image = use_signal(|| None::<(String, String, String)>);
    let mut focused_thread_idx = use_signal(|| 0usize);
    let is_refreshing = use_signal(|| false);
    let site_config = ChanSite::four_chan();

    let storage_dir = settings.read().storage_directory.clone();

    let initial_index = {
        let b = board_code.trim_matches('/').to_lowercase();
        let p = page;
        crate::model::api::client::load_cached_file(&storage_dir, &b, &format!("index_page_{}.json", p))
            .and_then(|text| crate::model::api::parse_index_page(&text).ok())
            .or_else(|| {
                if b == "g" && p == 1 {
                    crate::model::api::parse_index_page(crate::model::api::client::FIXTURE_INDEX_PAGE).ok()
                } else {
                    None
                }
            })
            .map(Ok)
    };
    let mut board_index = use_signal(|| initial_index);

    // Initial fetch and fetch on page change (remote -> local storage -> local viewing)
    let b_load = board_code.clone();
    let dir_load = storage_dir.clone();
    use_effect(move || {
        let b = b_load.clone();
        let p = *current_page.read();
        let dir = dir_load.clone();
        spawn(async move {
            let site_config = ChanSite::four_chan();
            let client = ChanClient::new(site_config);
            let res = client.fetch_index_page(&b, p, Some(&dir)).await;
            board_index.set(Some(res));
        });
    });

    // Periodic auto-update for board view when enabled
    let b_auto = board_code.clone();
    let dir_auto = storage_dir.clone();
    use_future(move || {
        let settings_sig = settings;
        let b = b_auto.clone();
        let dir = dir_auto.clone();
        let tree_sig = tree;
        async move {
            loop {
                tokio::time::sleep(tokio::time::Duration::from_secs(30)).await;
                if settings_sig.read().auto_update_threads {
                    let is_active = tree_sig.read().active_tab_id == Some(tab_id);
                    let p = *current_page.peek();
                    trigger_board_refresh(
                        is_refreshing,
                        focused_thread_idx,
                        b.clone(),
                        p,
                        dir.clone(),
                        board_index,
                        is_active,
                    );
                }
            }
        }
    });

    let index_data = board_index.read();

    // Compute filtered threads
    let query = search_filter.read().trim().to_lowercase();
    let filtered_threads: Vec<PageThread> = match &*index_data {
        Some(Ok(index_page)) => index_page
            .threads
            .iter()
            .filter(|t| {
                if query.is_empty() {
                    return true;
                }
                if let Some(op) = t.op() {
                    let sub_match = op.clean_sub().unwrap_or_default().to_lowercase().contains(&query);
                    let com_match = op.clean_com().unwrap_or_default().to_lowercase().contains(&query);
                    let name_match = op.clean_name().to_lowercase().contains(&query);
                    sub_match || com_match || name_match
                } else {
                    false
                }
            })
            .cloned()
            .collect(),
        _ => Vec::new(),
    };

    let mut filtered_threads_sig = use_signal(Vec::<PageThread>::new);
    filtered_threads_sig.set(filtered_threads.clone());

    // Matching thread indices for bottom search bar
    let matching_thread_indices: Vec<usize> = {
        let q = search_query.read().trim().to_lowercase();
        if q.is_empty() {
            Vec::new()
        } else {
            filtered_threads
                .iter()
                .enumerate()
                .filter(|(_, t)| {
                    if let Some(op) = t.op() {
                        let no_match = op.no.to_string().contains(&q);
                        let sub_match = op.clean_sub().unwrap_or_default().to_lowercase().contains(&q);
                        let com_match = op.clean_com().unwrap_or_default().to_lowercase().contains(&q);
                        let name_match = op.clean_name().to_lowercase().contains(&q);
                        let file_match = op.clean_filename().unwrap_or_default().to_lowercase().contains(&q);
                        no_match || sub_match || com_match || name_match || file_match
                    } else {
                        false
                    }
                })
                .map(|(i, _)| i)
                .collect()
        }
    };
    let current_match_idx = if matching_thread_indices.is_empty() {
        None
    } else if let Some(m_idx) = *active_match_idx.read() {
        if m_idx < matching_thread_indices.len() {
            Some(m_idx)
        } else {
            Some(0)
        }
    } else {
        Some(0)
    };

    // Keyboard navigation within board view (Rule 4)
    let mut tree_clone = tree;
    let b_code_key = board_code.clone();
    let site_key = site.clone();

    let command_bus = try_use_context::<Signal<Option<CommandEvent>>>();
    let mut last_cmd_id = use_signal(|| 0u64);

    let storage_dir_cmd = storage_dir.clone();
    // React to commands dispatched from the application root specifically for this active tab
    use_effect(move || {
        if let Some(bus) = command_bus
            && let Some(event) = *bus.read()
            && event.id != *last_cmd_id.peek()
            && (event.target_tab_id == Some(tab_id) || event.target_tab_id.is_none())
        {
            *last_cmd_id.write() = event.id;
            let threads = filtered_threads_sig.peek().clone();
            let total = threads.len();
            match event.command {
                AppCommand::NavigateNext => {
                    let curr = *focused_thread_idx.peek();
                    if curr + 1 < total {
                        let next = curr + 1;
                        *focused_thread_idx.write() = next;
                        if let Some(op) = threads[next].op() {
                            scroll_thread_into_view(tab_id, op.no);
                        }
                    }
                }
                AppCommand::NavigatePrev => {
                    let curr = *focused_thread_idx.peek();
                    if curr > 0 {
                        let prev = curr - 1;
                        *focused_thread_idx.write() = prev;
                        if let Some(op) = threads[prev].op() {
                            scroll_thread_into_view(tab_id, op.no);
                        }
                    }
                }
                AppCommand::NavigateTop => {
                    if total > 0 {
                        *focused_thread_idx.write() = 0;
                        if let Some(op) = threads[0].op() {
                            scroll_thread_into_view(tab_id, op.no);
                        }
                    }
                }
                AppCommand::NavigateBottom => {
                    if total > 0 {
                        let last = total - 1;
                        *focused_thread_idx.write() = last;
                        if let Some(op) = threads[last].op() {
                            scroll_thread_into_view(tab_id, op.no);
                        }
                    }
                }
                AppCommand::OpenSelected => {
                    let curr = *focused_thread_idx.peek();
                    if curr < threads.len()
                        && let Some(op) = threads[curr].op()
                    {
                        let thread_no = op.no;
                        let title = format!("/{}/ - {}", b_code_key, op.tab_title(36));
                        tree_clone.write().add_tab(
                            Some(tab_id),
                            title.clone(),
                            TabKind::thread(b_code_key.clone(), thread_no, title, site_key.clone()),
                        );
                    }
                }
                AppCommand::RefreshView => {
                    trigger_board_refresh(
                        is_refreshing,
                        focused_thread_idx,
                        b_code_key.clone(),
                        *current_page.peek(),
                        storage_dir_cmd.clone(),
                        board_index,
                        true,
                    );
                }
                AppCommand::ToggleInlineExpand => {
                    let _ = document::eval("if (window.__rschan_toggle_inline_expand) window.__rschan_toggle_inline_expand();");
                }
                AppCommand::ToggleAllInlineExpand => {
                    let _ = document::eval("if (window.__rschan_toggle_all_inline_expand) window.__rschan_toggle_all_inline_expand();");
                }
                AppCommand::ToggleVideoPlayback => {
                    let _ = document::eval("if (window.__rschan_toggle_video_playback) window.__rschan_toggle_video_playback();");
                }
                AppCommand::ToggleVideoMute => {
                    let _ = document::eval("if (window.__rschan_toggle_video_mute) window.__rschan_toggle_video_mute();");
                }
                AppCommand::NextPage => {
                    let p = *current_page.read();
                    if p < 10 {
                        let next_p = p + 1;
                        current_page.set(next_p);
                        let title = format!("/{}/ - Page {}", b_code_key, next_p);
                        let mut t = tree_clone.write();
                        t.rename_tab(tab_id, title);
                        if let Some(node) = t.get_node_mut(tab_id) {
                            node.kind = TabKind::Board {
                                board_code: b_code_key.clone(),
                                page: next_p,
                                site: site_key.clone(),
                            };
                        }
                    }
                }
                AppCommand::OpenSearch => {
                    is_search_open.set(true);
                    let _ = document::eval("let el = document.querySelector('.tab-pane-container.is-active .bottom-search-input'); if (el) { el.focus(); el.select(); }");
                }
                AppCommand::FindNext => {
                    let raw_q = search_query.peek().trim().to_string();
                    let q = if !raw_q.is_empty() {
                        raw_q.to_lowercase()
                    } else {
                        search_filter.peek().trim().to_lowercase()
                    };
                    let current_matching: Vec<usize> = if q.is_empty() {
                        Vec::new()
                    } else {
                        threads
                            .iter()
                            .enumerate()
                            .filter(|(_, t)| {
                                if let Some(op) = t.op() {
                                    let no_match = op.no.to_string().contains(&q);
                                    let sub_match = op.clean_sub().unwrap_or_default().to_lowercase().contains(&q);
                                    let com_match = op.clean_com().unwrap_or_default().to_lowercase().contains(&q);
                                    let name_match = op.clean_name().to_lowercase().contains(&q);
                                    let file_match = op.clean_filename().unwrap_or_default().to_lowercase().contains(&q);
                                    no_match || sub_match || com_match || name_match || file_match
                                } else {
                                    false
                                }
                            })
                            .map(|(i, _)| i)
                            .collect()
                    };
                    jump_to_next_thread_match(tab_id, &current_matching, active_match_idx, focused_thread_idx, &threads);
                }
                AppCommand::FindPrev => {
                    let raw_q = search_query.peek().trim().to_string();
                    let q = if !raw_q.is_empty() {
                        raw_q.to_lowercase()
                    } else {
                        search_filter.peek().trim().to_lowercase()
                    };
                    let current_matching: Vec<usize> = if q.is_empty() {
                        Vec::new()
                    } else {
                        threads
                            .iter()
                            .enumerate()
                            .filter(|(_, t)| {
                                if let Some(op) = t.op() {
                                    let no_match = op.no.to_string().contains(&q);
                                    let sub_match = op.clean_sub().unwrap_or_default().to_lowercase().contains(&q);
                                    let com_match = op.clean_com().unwrap_or_default().to_lowercase().contains(&q);
                                    let name_match = op.clean_name().to_lowercase().contains(&q);
                                    let file_match = op.clean_filename().unwrap_or_default().to_lowercase().contains(&q);
                                    no_match || sub_match || com_match || name_match || file_match
                                } else {
                                    false
                                }
                            })
                            .map(|(i, _)| i)
                            .collect()
                    };
                    jump_to_prev_thread_match(tab_id, &current_matching, active_match_idx, focused_thread_idx, &threads);
                }
                AppCommand::PrevPage => {
                    let p = *current_page.read();
                    if p > 1 {
                        let prev_p = p - 1;
                        current_page.set(prev_p);
                        let title = format!("/{}/ - Page {}", b_code_key, prev_p);
                        let mut t = tree_clone.write();
                        t.rename_tab(tab_id, title);
                        if let Some(node) = t.get_node_mut(tab_id) {
                            node.kind = TabKind::Board {
                                board_code: b_code_key.clone(),
                                page: prev_p,
                                site: site_key.clone(),
                            };
                        }
                    }
                }
                AppCommand::CloseOverlay => {
                    let _ = document::eval("if (window.__rschan_close_inline_expand) window.__rschan_close_inline_expand();");
                    if *is_search_open.peek() {
                        is_search_open.set(false);
                    } else {
                        expanded_image.set(None);
                    }
                }
                _ => {}
            }
        }
    });

    let title_board_display = board_code.clone();

    rsx! {
        div {
            class: "board-view-container",

            button {
                class: "btn-trigger-open-search",
                style: "display: none;",
                onclick: move |_| {
                    is_search_open.set(true);
                    let _ = document::eval("let el = document.querySelector('.tab-pane-container.is-active .bottom-search-input'); if (el) { el.focus(); el.select(); }");
                },
            }

            // Board Header Toolbar
            div {
                class: "board-toolbar",
                div {
                    class: "toolbar-left",
                    h1 { class: "board-title", "/{title_board_display}/ - Board Index" }
                    span { class: "board-page-pill", "Page {current_page}" }
                }

                div {
                    class: "toolbar-center",
                    div {
                        class: "board-search-box",
                        span { class: "search-icon", "🔍" }
                        input {
                            class: "board-search-input",
                            placeholder: "Filter threads on page...",
                            value: "{search_filter}",
                            oninput: move |e| search_filter.set(e.value()),
                            onkeydown: move |e| {
                                e.stop_propagation();
                                if e.key() == Key::Enter || e.key() == Key::Escape {
                                    e.prevent_default();
                                    let _ = document::eval("if (window.__rschan_focus_content) window.__rschan_focus_content(); else { let el = document.querySelector('.app-root'); if (el) el.focus(); }");
                                }
                            },
                        }
                        if !search_filter.read().is_empty() {
                            button {
                                class: "search-clear-btn",
                                onclick: move |_| search_filter.set(String::new()),
                                "×"
                            }
                        }
                    }
                }

                div {
                    class: "toolbar-right",
                    button {
                        class: "btn btn-secondary btn-sm",
                        title: "Refresh page (R)",
                        disabled: *is_refreshing.read(),
                        onclick: {
                            let b = board_code.clone();
                            let dir = storage_dir.clone();
                            move |_| {
                                trigger_board_refresh(
                                    is_refreshing,
                                    focused_thread_idx,
                                    b.clone(),
                                    *current_page.peek(),
                                    dir.clone(),
                                    board_index,
                                    true,
                                );
                            }
                        },
                        if *is_refreshing.read() { "🔄 Refreshing..." } else { "🔄 Refresh" }
                    }
                    button {
                        class: "btn btn-secondary btn-sm",
                        title: "Previous page (P)",
                        disabled: *current_page.read() <= 1,
                        onclick: {
                            let b_code = board_code.clone();
                            let s_str = site.clone();
                            move |_| {
                                let p = *current_page.read();
                                if p > 1 {
                                    let prev_p = p - 1;
                                    current_page.set(prev_p);
                                    focused_thread_idx.set(0);
                                    scroll_board_to_top();
                                    let mut t = tree.write();
                                    t.rename_tab(tab_id, format!("/{}/ - Page {}", b_code, prev_p));
                                    if let Some(node) = t.get_node_mut(tab_id) {
                                        node.kind = TabKind::Board {
                                            board_code: b_code.clone(),
                                            page: prev_p,
                                            site: s_str.clone(),
                                        };
                                    }
                                }
                            }
                        },
                        "◀ Prev"
                    }
                    button {
                        class: "btn btn-secondary btn-sm",
                        title: "Next page (N)",
                        disabled: *current_page.read() >= 10,
                        onclick: {
                            let b_code = board_code.clone();
                            let s_str = site.clone();
                            move |_| {
                                let p = *current_page.read();
                                if p < 10 {
                                    let next_p = p + 1;
                                    current_page.set(next_p);
                                    focused_thread_idx.set(0);
                                    scroll_board_to_top();
                                    let mut t = tree.write();
                                    t.rename_tab(tab_id, format!("/{}/ - Page {}", b_code, next_p));
                                    if let Some(node) = t.get_node_mut(tab_id) {
                                        node.kind = TabKind::Board {
                                            board_code: b_code.clone(),
                                            page: next_p,
                                            site: s_str.clone(),
                                        };
                                    }
                                }
                            }
                        },
                        "Next ▶"
                    }
                }
            }

            // Top Pagination Bar
            PaginationBar {
                current_page: *current_page.read(),
                on_change_page: {
                    let b_code = board_code.clone();
                    let s_str = site.clone();
                    move |p| {
                        current_page.set(p);
                        focused_thread_idx.set(0);
                        scroll_board_to_top();
                        let mut t = tree.write();
                        t.rename_tab(tab_id, format!("/{}/ - Page {}", b_code, p));
                        if let Some(node) = t.get_node_mut(tab_id) {
                            node.kind = TabKind::Board {
                                board_code: b_code.clone(),
                                page: p,
                                site: s_str.clone(),
                            };
                        }
                    }
                },
            }

            // Main Index Content
            match &*index_data {
                Some(Ok(_)) => {
                    if filtered_threads.is_empty() {
                        rsx! {
                            div {
                                class: "board-empty-results",
                                p { "No threads matched your filter." }
                                button {
                                    class: "btn btn-secondary btn-sm",
                                    onclick: move |_| search_filter.set(String::new()),
                                    "Clear Filter"
                                }
                            }
                        }
                    } else {
                        rsx! {
                            div {
                                class: "threads-stream",
                                for (idx, thread) in filtered_threads.iter().enumerate() {
                                    ThreadCard {
                                        key: "{thread.op().map(|o| o.no).unwrap_or(idx as u64)}-{idx}",
                                        tab_id: tab_id,
                                        thread: thread.clone(),
                                        board_code: board_code.clone(),
                                        site: site_config.clone(),
                                        storage_dir: settings.read().storage_directory.clone(),
                                        is_focused: *focused_thread_idx.read() == idx,
                                        on_focus: move |_| focused_thread_idx.set(idx),
                                        on_open: {
                                            let b_code = board_code.clone();
                                            let s_str = site.clone();
                                            move |(thread_no, title_summary): (u64, String)| {
                                                let title = format!("/{}/ - {}", b_code, title_summary);
                                                tree.write().add_tab(
                                                    Some(tab_id),
                                                    title.clone(),
                                                    TabKind::thread(b_code.clone(), thread_no, title, s_str.clone()),
                                                );
                                            }
                                        },
                                        expanded_image: expanded_image,
                                    }
                                }
                            }
                        }
                    }
                }
                Some(Err(err)) => rsx! {
                    div {
                        class: "board-error-card",
                        h3 { "Unable to load board index" }
                        p { "{err}" }
                        button {
                            class: "btn btn-primary btn-sm",
                            disabled: *is_refreshing.read(),
                            onclick: {
                                let b = board_code.clone();
                                let dir = storage_dir.clone();
                                move |_| {
                                    trigger_board_refresh(
                                        is_refreshing,
                                        focused_thread_idx,
                                        b.clone(),
                                        *current_page.peek(),
                                        dir.clone(),
                                        board_index,
                                        true,
                                    );
                                }
                            },
                            if *is_refreshing.read() { "Retrying..." } else { "Retry" }
                        }
                    }
                },
                None => rsx! {
                    div {
                        class: "board-loading-state",
                        div { class: "loading-spinner" }
                        p { "Loading /{board_code}/ page {current_page}..." }
                    }
                }
            }

            // Bottom Pagination Bar
            PaginationBar {
                current_page: *current_page.read(),
                on_change_page: {
                    let b_code = board_code.clone();
                    let s_str = site.clone();
                    move |p| {
                        current_page.set(p);
                        focused_thread_idx.set(0);
                        scroll_board_to_top();
                        let mut t = tree.write();
                        t.rename_tab(tab_id, format!("/{}/ - Page {}", b_code, p));
                        if let Some(node) = t.get_node_mut(tab_id) {
                            node.kind = TabKind::Board {
                                board_code: b_code.clone(),
                                page: p,
                                site: s_str.clone(),
                            };
                        }
                    }
                },
            }

            // Image Lightbox Preview Modal
            if let Some((url, filename, meta)) = expanded_image.read().clone() {
                div {
                    class: "lightbox-backdrop",
                    onclick: move |_| expanded_image.set(None),
                    div {
                        class: "lightbox-content",
                        onclick: move |e| e.stop_propagation(),
                        div {
                            class: "lightbox-header",
                            span { class: "lightbox-title", "{filename} ({meta})" }
                            button {
                                class: "btn-close",
                                onclick: move |_| expanded_image.set(None),
                                "×"
                            }
                        }
                        div {
                            class: "lightbox-body",
                            if url.ends_with(".webm") || url.ends_with(".mp4") {
                                video {
                                    src: "{crate::model::api::to_media_stream_url(&url)}",
                                    class: "lightbox-video",
                                    controls: true,
                                    autoplay: true,
                                    loop: true,
                                    playsinline: true,
                                }
                            } else {
                                img {
                                    src: "{url}",
                                    class: "lightbox-img",
                                    alt: "{filename}",
                                }
                            }
                        }
                    }
                }
            }

            // Bottom Search Bar
            if *is_search_open.read() {
                {
                    let matching_for_bar = matching_thread_indices.clone();
                    let threads_for_bar = filtered_threads.clone();
                    let matching_for_bar_prev = matching_thread_indices.clone();
                    let threads_for_bar_prev = filtered_threads.clone();
                    rsx! {
                        BottomSearchBar {
                            query: search_query,
                            match_count: matching_thread_indices.len(),
                            current_match_idx: current_match_idx,
                            on_next: move |_| jump_to_next_thread_match(tab_id, &matching_for_bar, active_match_idx, focused_thread_idx, &threads_for_bar),
                            on_prev: move |_| jump_to_prev_thread_match(tab_id, &matching_for_bar_prev, active_match_idx, focused_thread_idx, &threads_for_bar_prev),
                            on_close: move |_| is_search_open.set(false),
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn ThreadCard(
    tab_id: TabId,
    thread: PageThread,
    board_code: String,
    site: ChanSite,
    storage_dir: std::path::PathBuf,
    is_focused: bool,
    on_focus: EventHandler<()>,
    on_open: EventHandler<(u64, String)>,
    mut expanded_image: Signal<Option<(String, String, String)>>,
) -> Element {
    let Some(op) = thread.op() else { return rsx! {}; };
    let op_no = op.no;
    let subject = op.clean_sub().unwrap_or_default();
    let title_summary = op.tab_title(36);
    let teaser_replies = thread.replies();

    let omitted_posts = op.omitted_posts.unwrap_or(0);
    let omitted_images = op.omitted_images.unwrap_or(0);

    let replies_count = op.replies.unwrap_or(teaser_replies.len() as u32);
    let images_count = op.images.unwrap_or(0);

    let card_class = format!("thread-card {}", if is_focused { "is-focused" } else { "" });
    let card_id = format!("thread-{}", op_no);
    let thumb_id = format!("thumb-thread-{}", op_no);

    rsx! {
        article {
            class: "{card_class}",
            id: "{card_id}",
            onclick: {
                let p_no = op_no;
                move |_| {
                    on_focus.call(());
                    let script = format!(
                        "let card = document.querySelector('.tab-pane-container.is-active #thread-{}') || document.getElementById('thread-{}'); if (card && window.__rschan_focus_card) window.__rschan_focus_card(card);",
                        p_no, p_no
                    );
                    let _ = document::eval(&script);
                }
            },
            ondoubleclick: {
                let sub = subject.clone();
                move |_| on_open.call((op_no, sub.clone()))
            },

            // OP Post Block
            div {
                class: "thread-op-wrapper",
                // Left column: Image / Media thumbnail
                if op.has_file() {
                    {
                        let ym = thread.year_month();
                        let thumb_url = op.board_view_thumbnail_url(&board_code, &ym, &storage_dir);
                        let full_url = op.board_view_image_url(&board_code, &ym, &storage_dir);
                        let fname = op.clean_filename().unwrap_or_else(|| "image".to_string());
                        let ext = op.ext.clone().unwrap_or_default();
                        let fullname = format!("{}{}", fname, ext);
                        let dim = format!("{}x{}", op.w.unwrap_or(0), op.h.unwrap_or(0));
                        let size_str = format_filesize(op.fsize.unwrap_or(0));
                        let meta_desc = format!("{}, {}", dim, size_str);

                        rsx! {
                            div {
                                class: "post-file-box",
                                div {
                                    class: "file-meta-line",
                                    style: "cursor: pointer;",
                                    onclick: {
                                        let p_no = op_no;
                                        let b = board_code.clone();
                                        let dir = storage_dir.clone();
                                        let s = site.clone();
                                        let op_c = op.clone();
                                        let ym_c = ym.clone();
                                        move |e| {
                                            e.stop_propagation();
                                            if op_c.has_file() {
                                                let b = b.clone();
                                                let dir = dir.clone();
                                                let s = s.clone();
                                                let op = op_c.clone();
                                                let ym = ym_c.clone();
                                                tokio::spawn(async move {
                                                    let client = ChanClient::new(s.clone());
                                                    if let Some(orig_url) = op.image_url(&s, &b) {
                                                        let ext = op.ext.clone().unwrap_or_else(|| ".jpg".to_string());
                                                        let clean_ext = if ext.starts_with('.') { ext } else { format!(".{}", ext) };
                                                        let orig_fname = format!("{}{}", op.tim.unwrap_or(op.no), clean_ext);
                                                        let _ = client.download_and_save_board_original(&b, &ym, &orig_url, &orig_fname, &dir).await;
                                                    }
                                                });
                                            }
                                            let script = format!(
                                                "let target = document.querySelector('.tab-pane-container.is-active #thumb-thread-{} .file-thumbnail') || document.querySelector('#thumb-thread-{} .file-thumbnail'); if (target && window.__rschan_toggle_inline_expand_img) window.__rschan_toggle_inline_expand_img(target);",
                                                p_no, p_no
                                            );
                                            let _ = document::eval(&script);
                                        }
                                    },
                                    span { class: "file-name-label", title: "{fullname}", "{fullname}" }
                                    span { class: "file-dimensions", "({meta_desc})" }
                                }
                                div {
                                    class: "file-thumb-container",
                                    id: "{thumb_id}",
                                    onclick: {
                                        let p_no = op_no;
                                        let b = board_code.clone();
                                        let dir = storage_dir.clone();
                                        let s = site.clone();
                                        let op_c = op.clone();
                                        let ym_c = ym.clone();
                                        move |e| {
                                            e.stop_propagation();
                                            if op_c.has_file() {
                                                let b = b.clone();
                                                let dir = dir.clone();
                                                let s = s.clone();
                                                let op = op_c.clone();
                                                let ym = ym_c.clone();
                                                tokio::spawn(async move {
                                                    let client = ChanClient::new(s.clone());
                                                    if let Some(orig_url) = op.image_url(&s, &b) {
                                                        let ext = op.ext.clone().unwrap_or_else(|| ".jpg".to_string());
                                                        let clean_ext = if ext.starts_with('.') { ext } else { format!(".{}", ext) };
                                                        let orig_fname = format!("{}{}", op.tim.unwrap_or(op.no), clean_ext);
                                                        let _ = client.download_and_save_board_original(&b, &ym, &orig_url, &orig_fname, &dir).await;
                                                    }
                                                });
                                            }
                                            let script = format!(
                                                "let target = document.querySelector('.tab-pane-container.is-active #thumb-thread-{} .file-thumbnail') || document.querySelector('#thumb-thread-{} .file-thumbnail'); if (target && window.__rschan_toggle_inline_expand_img) window.__rschan_toggle_inline_expand_img(target);",
                                                p_no, p_no
                                            );
                                            let _ = document::eval(&script);
                                        }
                                    },
                                    if let Some(src) = thumb_url {
                                        img {
                                            class: "file-thumbnail",
                                            src: "{src}",
                                            "data-thumb-src": "{src}",
                                            "data-full-src": "{full_url.clone().unwrap_or_default()}",
                                            "data-is-video": if op.is_video() { "true" } else { "false" },
                                            alt: "{fullname}",
                                            loading: "eager",
                                        }
                                    }
                                    if op.is_video() {
                                        span {
                                            class: "video-tag-overlay",
                                            if op.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".mp4")).unwrap_or(false) {
                                                "▶ MP4"
                                            } else {
                                                "▶ WEBM"
                                            }
                                        }
                                    }
                                    if op.is_spoiler() {
                                        span { class: "spoiler-tag-overlay", "SPOILER" }
                                    }
                                }
                            }
                        }
                    }
                }

                // Right column: Post content (Header, Subject, Comment, Actions)
                div {
                    class: "post-main-content",
                    // Post Metadata Header
                    div {
                        class: "post-header",
                        span { class: "post-no-badge", "#{op.no}" }
                        if op.is_sticky() {
                            span { class: "badge badge-warning", "📌 Sticky" }
                        }
                        if op.is_closed() {
                            span { class: "badge badge-danger", "🔒 Closed" }
                        }
                        if let Some(flag_src) = op.local_flag_url(&storage_dir) {
                            img {
                                class: "country-flag-icon",
                                src: "{flag_src}",
                                title: op.country_name.as_deref().unwrap_or(""),
                                alt: "flag",
                                loading: "eager",
                            }
                        }
                        span { class: "post-author", "{op.clean_name()}" }
                        if let Some(trip) = &op.trip {
                            span { class: "post-tripcode", "{trip}" }
                        }
                        if let Some(poster_id) = &op.id {
                            span { class: "post-user-id", "ID: {poster_id}" }
                        }
                        if let Some(cap) = &op.capcode {
                            span { class: "badge badge-danger", "## {cap}" }
                        }
                        if let Some(now) = &op.now {
                            span { class: "post-date-time", "{now}" }
                        }
                    }

                    // Thread Subject Line
                    if let Some(sub) = op.clean_sub() {
                        h2 { class: "thread-subject", "{sub}" }
                    }

                    // Comment Body with Greentext Formatting
                    div {
                        class: "post-comment-body",
                        FormattedComment { comment: op.com.clone().unwrap_or_default() }
                    }

                    // Footer Action Bar
                    div {
                        class: "thread-card-footer",
                        div {
                            class: "thread-stats-pill",
                            span { class: "stat-item", "💬 {replies_count} replies" }
                            if images_count > 0 {
                                span { class: "stat-separator", "•" }
                                span { class: "stat-item", "📷 {images_count} images" }
                            }
                        }
                        div {
                            class: "thread-actions-group",
                            button {
                                class: "btn btn-primary btn-sm btn-open-thread",
                                title: "Open this thread in a new tab (Enter / O)",
                                onclick: {
                                    let summary = title_summary.clone();
                                    move |e| {
                                        e.stop_propagation();
                                        on_open.call((op_no, summary.clone()));
                                    }
                                },
                                "Open Thread →"
                            }
                        }
                    }
                }
            }

            // Omitted Replies Notice
            if omitted_posts > 0 || omitted_images > 0 {
                div {
                    class: "omitted-posts-banner",
                    onclick: {
                        let summary = title_summary.clone();
                        move |e| {
                            e.stop_propagation();
                            on_open.call((op_no, summary.clone()));
                        }
                    },
                    span { "⋯ {omitted_posts} posts and {omitted_images} images omitted. Click to view full thread →" }
                }
            }

            // Teaser Replies
            if !teaser_replies.is_empty() {
                div {
                    class: "thread-teaser-replies",
                    for reply in teaser_replies {
                        TeaserReplyCard {
                            thread_no: op_no,
                            year_month: thread.year_month(),
                            reply: reply.clone(),
                            board_code: board_code.clone(),
                            site: site.clone(),
                            storage_dir: storage_dir.clone(),
                            expanded_image: expanded_image,
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn TeaserReplyCard(
    thread_no: u64,
    year_month: String,
    reply: Post,
    board_code: String,
    site: ChanSite,
    storage_dir: std::path::PathBuf,
    mut expanded_image: Signal<Option<(String, String, String)>>,
) -> Element {
    rsx! {
        div {
            class: "teaser-reply-card",
            // Header Line
            div {
                class: "reply-header",
                span { class: "reply-no", "#{reply.no}" }
                if let Some(flag_src) = reply.local_flag_url(&storage_dir) {
                    img {
                        class: "country-flag-icon",
                        src: "{flag_src}",
                        alt: "flag",
                        loading: "eager",
                    }
                }
                span { class: "reply-author", "{reply.clean_name()}" }
                if let Some(trip) = &reply.trip {
                    span { class: "post-tripcode", "{trip}" }
                }
                if let Some(uid) = &reply.id {
                    span { class: "post-user-id", "ID: {uid}" }
                }
                if let Some(now) = &reply.now {
                    span { class: "reply-time", "{now}" }
                }
            }

            // Body
            div {
                class: "reply-body",
                if reply.has_file() {
                    {
                        let thumb_url = reply.board_view_thumbnail_url(&board_code, &year_month, &storage_dir);
                        let full_url = reply.board_view_image_url(&board_code, &year_month, &storage_dir);
                        let fname = reply.clean_filename().unwrap_or_else(|| "thumb".to_string());
                        let ext = reply.ext.clone().unwrap_or_default();
                        let fullname = format!("{}{}", fname, ext);
                        let meta_desc = format!("{}x{}, {}", reply.w.unwrap_or(0), reply.h.unwrap_or(0), format_filesize(reply.fsize.unwrap_or(0)));

                        rsx! {
                            div {
                                class: "reply-file-thumb",
                                onclick: {
                                    let b = board_code.clone();
                                    let dir = storage_dir.clone();
                                    let s = site.clone();
                                    let r_clone = reply.clone();
                                    let ym_c = year_month.clone();
                                    let f_url = full_url.clone();
                                    let f_name = fullname.clone();
                                    let m_desc = meta_desc.clone();
                                    move |e| {
                                        e.stop_propagation();
                                        if r_clone.has_file() {
                                            let b = b.clone();
                                            let dir = dir.clone();
                                            let s = s.clone();
                                            let r = r_clone.clone();
                                            let ym = ym_c.clone();
                                            tokio::spawn(async move {
                                                let client = ChanClient::new(s.clone());
                                                if let Some(orig_url) = r.image_url(&s, &b) {
                                                    let ext = r.ext.clone().unwrap_or_else(|| ".jpg".to_string());
                                                    let clean_ext = if ext.starts_with('.') { ext } else { format!(".{}", ext) };
                                                    let orig_fname = format!("{}{}", r.tim.unwrap_or(r.no), clean_ext);
                                                    let _ = client.download_and_save_board_original(&b, &ym, &orig_url, &orig_fname, &dir).await;
                                                }
                                            });
                                        }
                                        if let Some(url) = f_url.clone() {
                                            expanded_image.set(Some((url, f_name.clone(), m_desc.clone())));
                                        }
                                    }
                                },
                                if let Some(src) = thumb_url {
                                    img {
                                        src: "{src}",
                                        class: "reply-img",
                                        alt: "{fullname}",
                                        loading: "eager",
                                    }
                                }
                            }
                        }
                    }
                }

                div {
                    class: "reply-comment-wrapper",
                    FormattedComment { comment: reply.com.clone().unwrap_or_default() }
                }
            }
        }
    }
}

/// Renders 4chan comment HTML with clean paragraph breaks and greentext styling.
#[component]
fn FormattedComment(comment: String) -> Element {
    let clean = clean_html_comment(&comment);

    rsx! {
        div {
            class: "formatted-comment",
            for line in clean.lines() {
                if line.trim().starts_with('>') && !line.trim().starts_with(">>") {
                    p { class: "comment-line greentext", "{line}" }
                } else if line.trim().starts_with(">>") {
                    p { class: "comment-line quotelink", "{line}" }
                } else {
                    p { class: "comment-line", "{line}" }
                }
            }
        }
    }
}

#[component]
fn PaginationBar(current_page: u32, on_change_page: EventHandler<u32>) -> Element {
    let pages = 1..=10;

    rsx! {
        nav {
            class: "pagination-bar",
            span { class: "pagination-label", "Pages:" }
            for p in pages {
                button {
                    class: format!("pagination-btn {}", if p == current_page { "active" } else { "" }),
                    onclick: move |_| on_change_page.call(p),
                    "{p}"
                }
            }
        }
    }
}

fn clean_html_comment(raw: &str) -> String {
    crate::model::api::clean_html_comment(raw)
}

fn format_filesize(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn scroll_thread_into_view(_tab_id: TabId, op_no: u64) {
    let script = format!(
        "let el = document.querySelector('.tab-pane-container.is-active #thread-{}') || document.getElementById('thread-{}'); \
         if (el) {{ \
             if (window.__rschan_scroll_card_into_view) window.__rschan_scroll_card_into_view(el, 'auto'); \
             else el.scrollIntoView({{ behavior: 'auto', block: 'nearest' }}); \
         }}",
        op_no, op_no
    );
    let _ = document::eval(&script);
}

fn jump_to_thread_match_idx(
    tab_id: TabId,
    matching: &[usize],
    target_m_idx: usize,
    mut active_match_idx: Signal<Option<usize>>,
    mut focused_idx: Signal<usize>,
    threads: &[PageThread],
) {
    if matching.is_empty() || threads.is_empty() || target_m_idx >= matching.len() {
        return;
    }
    active_match_idx.set(Some(target_m_idx));
    let target_thread_idx = matching[target_m_idx];
    if let Ok(mut w) = focused_idx.try_write() {
        *w = target_thread_idx;
    }
    if let Some(op) = threads.get(target_thread_idx).and_then(|t| t.op()) {
        scroll_thread_into_view(tab_id, op.no);
    }
}

fn jump_to_next_thread_match(
    tab_id: TabId,
    matching: &[usize],
    active_match_idx: Signal<Option<usize>>,
    focused_idx: Signal<usize>,
    threads: &[PageThread],
) {
    if matching.is_empty() || threads.is_empty() {
        return;
    }
    let next_m_idx = match *active_match_idx.peek() {
        Some(curr_m) => (curr_m + 1) % matching.len(),
        None => 0,
    };
    jump_to_thread_match_idx(tab_id, matching, next_m_idx, active_match_idx, focused_idx, threads);
}

fn jump_to_prev_thread_match(
    tab_id: TabId,
    matching: &[usize],
    active_match_idx: Signal<Option<usize>>,
    focused_idx: Signal<usize>,
    threads: &[PageThread],
) {
    if matching.is_empty() || threads.is_empty() {
        return;
    }
    let prev_m_idx = match *active_match_idx.peek() {
        Some(curr_m) => {
            if curr_m == 0 {
                matching.len() - 1
            } else {
                curr_m - 1
            }
        }
        None => matching.len().saturating_sub(1),
    };
    jump_to_thread_match_idx(tab_id, matching, prev_m_idx, active_match_idx, focused_idx, threads);
}
