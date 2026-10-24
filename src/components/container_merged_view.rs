use dioxus::prelude::*;
use crate::components::content::ContainerDashboard;
use crate::components::search_bar::BottomSearchBar;
use crate::model::api::client::ChanClient;
use crate::model::api::endpoint::ChanSite;
use crate::model::api::post::Post;
use crate::model::command::{AppCommand, CommandEvent};
use crate::model::settings::AppSettings;
use crate::model::tab::{ChildThreadInfo, TabId, TabTree};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerViewMode {
    All,
    ImagesOnly,
    Gallery,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedPostItem {
    pub post: Post,
    pub board_code: String,
    pub thread_no: u64,
}

#[component]
pub fn ContainerMergedView(
    container_id: TabId,
    container_title: String,
    child_threads: Vec<ChildThreadInfo>,
    mut tree: Signal<TabTree>,
    settings: Signal<AppSettings>,
    on_new_tab: EventHandler<Option<TabId>>,
    on_new_container: EventHandler<Option<TabId>>,
) -> Element {
    let mut view_mode = use_signal(|| ContainerViewMode::All);
    let mut show_dashboard = use_signal(|| false);
    let mut search_filter = use_signal(String::new);
    let mut is_search_open = use_signal(|| false);
    let search_query = use_signal(String::new);
    let active_match_idx = use_signal(|| None::<usize>);
    let mut expanded_image_idx = use_signal(|| None::<usize>);
    let mut focused_post_idx = use_signal(|| 0usize);
    let mut refresh_counter = use_signal(|| 0u32);

    let site_config = ChanSite::four_chan();
    let client = ChanClient::new(site_config.clone());

    let storage_dir = settings.read().storage_directory.clone();

    // Periodic auto-update for merged container child threads when enabled
    use_future(move || {
        let settings_sig = settings;
        let mut counter = refresh_counter;
        async move {
            loop {
                tokio::time::sleep(tokio::time::Duration::from_secs(30)).await;
                if settings_sig.read().auto_update_threads {
                    let r = *counter.read();
                    counter.set(r + 1);
                }
            }
        }
    });

    // Asynchronously loads and merges all child threads recursively
    let merged_resource = use_resource(move || {
        let client = client.clone();
        let dir = storage_dir.clone();
        let _ = *refresh_counter.read();

        // Subscribe to tree signal so adding/moving child threads immediately re-fetches and re-merges!
        let current_tree = tree.read();
        let threads = current_tree.collect_child_threads(container_id);

        async move {
            let mut combined_items: Vec<MergedPostItem> = Vec::new();

            for t in &threads {
                if let Ok(thread) = client.fetch_thread(&t.board_code, t.thread_no, Some(&dir)).await {
                    for post in thread.posts {
                        combined_items.push(MergedPostItem {
                            post,
                            board_code: t.board_code.clone(),
                            thread_no: t.thread_no,
                        });
                    }
                }
            }

            // Sort chronologically and deduplicate strictly by (board, thread_no, post_no)
            combined_items.sort_by_key(|item| item.post.time);
            combined_items.dedup_by_key(|item| (item.board_code.clone(), item.thread_no, item.post.no));

            combined_items
        }
    });

    let current_child_threads = tree.read().collect_child_threads(container_id);

    let merged_data = merged_resource.read();

    let all_items: Vec<MergedPostItem> = match &*merged_data {
        Some(items) => items.clone(),
        None => Vec::new(),
    };

    // Pre-calculate reply backlinks map with use_memo so it only computes on data load
    let items_for_backlinks = all_items.clone();
    let backlinks = use_memo(move || {
        let mut map: HashMap<u64, Vec<u64>> = HashMap::new();
        for item in &items_for_backlinks {
            for quoted_no in item.post.extract_reply_quotes() {
                map.entry(quoted_no).or_default().push(item.post.no);
            }
        }
        map
    });

    // Filter posts according to active view mode & search query
    let query = search_filter.read().trim().to_lowercase();
    let filtered_items: Vec<MergedPostItem> = all_items
        .iter()
        .filter(|item| {
            if *view_mode.read() == ContainerViewMode::ImagesOnly && !item.post.has_file() {
                return false;
            }
            if query.is_empty() {
                return true;
            }
            let sub_match = item.post.clean_sub().unwrap_or_default().to_lowercase().contains(&query);
            let com_match = item.post.clean_com().unwrap_or_default().to_lowercase().contains(&query);
            let name_match = item.post.clean_name().to_lowercase().contains(&query);
            let no_match = item.post.no.to_string().contains(&query);
            let board_match = item.board_code.to_lowercase().contains(&query);
            sub_match || com_match || name_match || no_match || board_match
        })
        .cloned()
        .collect();

    let gallery_items: Vec<MergedPostItem> = all_items.iter().filter(|i| i.post.has_file()).cloned().collect();
    let total_gallery = gallery_items.len();

    // Matching item indices for bottom search bar
    let matching_item_indices: Vec<usize> = {
        let q = search_query.read().trim().to_lowercase();
        if q.is_empty() {
            Vec::new()
        } else {
            filtered_items
                .iter()
                .enumerate()
                .filter(|(_, item)| {
                    let no_match = item.post.no.to_string().contains(&q);
                    let sub_match = item.post.clean_sub().unwrap_or_default().to_lowercase().contains(&q);
                    let com_match = item.post.clean_com().unwrap_or_default().to_lowercase().contains(&q);
                    let name_match = item.post.clean_name().to_lowercase().contains(&q);
                    let file_match = item.post.clean_filename().unwrap_or_default().to_lowercase().contains(&q);
                    let board_match = item.board_code.to_lowercase().contains(&q);
                    no_match || sub_match || com_match || name_match || file_match || board_match
                })
                .map(|(i, _)| i)
                .collect()
        }
    };
    let current_match_idx = if matching_item_indices.is_empty() {
        None
    } else if let Some(m_idx) = *active_match_idx.read() {
        if m_idx < matching_item_indices.len() {
            Some(m_idx)
        } else {
            Some(0)
        }
    } else {
        Some(0)
    };

    let mut filtered_items_sig = use_signal(Vec::<MergedPostItem>::new);
    filtered_items_sig.set(filtered_items.clone());

    let command_bus = try_use_context::<Signal<Option<CommandEvent>>>();
    let mut last_cmd_id = use_signal(|| 0u64);

    // React to commands dispatched from the application root specifically for this active container
    use_effect(move || {
        if let Some(bus) = command_bus
            && let Some(event) = *bus.read()
            && event.id != *last_cmd_id.peek()
            && (event.target_tab_id == Some(container_id) || event.target_tab_id.is_none())
        {
            *last_cmd_id.write() = event.id;
            let items = filtered_items_sig.peek().clone();
            let raw_q = search_query.peek().trim().to_string();
            let q = if !raw_q.is_empty() {
                raw_q.to_lowercase()
            } else {
                search_filter.peek().trim().to_lowercase()
            };
            let current_matching: Vec<usize> = if q.is_empty() {
                Vec::new()
            } else {
                items
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| {
                        let no_match = item.post.no.to_string().contains(&q);
                        let sub_match = item.post.clean_sub().unwrap_or_default().to_lowercase().contains(&q);
                        let com_match = item.post.clean_com().unwrap_or_default().to_lowercase().contains(&q);
                        let name_match = item.post.clean_name().to_lowercase().contains(&q);
                        let file_match = item.post.clean_filename().unwrap_or_default().to_lowercase().contains(&q);
                        no_match || sub_match || com_match || name_match || file_match
                    })
                    .map(|(i, _)| i)
                    .collect()
            };

            match event.command {
                AppCommand::OpenSearch => {
                    is_search_open.set(true);
                    let _ = document::eval("let el = document.querySelector('.tab-pane-container.is-active .bottom-search-input'); if (el) { el.focus(); el.select(); }");
                }
                AppCommand::FindNext => {
                    jump_to_next_item_match(&current_matching, active_match_idx, focused_post_idx, &items);
                }
                AppCommand::FindPrev => {
                    jump_to_prev_item_match(&current_matching, active_match_idx, focused_post_idx, &items);
                }
                AppCommand::NavigateNext => {
                    let _ = document::eval("if (window.__rschan_navigate_next) window.__rschan_navigate_next();");
                }
                AppCommand::NavigatePrev => {
                    let _ = document::eval("if (window.__rschan_navigate_prev) window.__rschan_navigate_prev();");
                }
                AppCommand::NavigateTop => {
                    let _ = document::eval("if (window.__rschan_navigate_top) window.__rschan_navigate_top();");
                }
                AppCommand::NavigateBottom => {
                    let _ = document::eval("if (window.__rschan_navigate_bottom) window.__rschan_navigate_bottom();");
                }
                AppCommand::ToggleImagesOnly => {
                    let next = match *view_mode.read() {
                        ContainerViewMode::ImagesOnly => ContainerViewMode::All,
                        _ => ContainerViewMode::ImagesOnly,
                    };
                    view_mode.set(next);
                }
                AppCommand::ToggleGallery => {
                    let next = match *view_mode.read() {
                        ContainerViewMode::Gallery => ContainerViewMode::All,
                        _ => ContainerViewMode::Gallery,
                    };
                    view_mode.set(next);
                }
                AppCommand::RefreshView => {
                    let r = *refresh_counter.read();
                    refresh_counter.set(r + 1);
                }
                AppCommand::OpenSelected | AppCommand::ToggleInlineExpand => {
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
                AppCommand::ExpandImage => {
                    let _ = document::eval(
                        "let thumb = document.querySelector('.tab-pane-container.is-active .post-card.is-focused .file-thumb-container, .tab-pane-container.is-active .gallery-item-card.is-focused'); if (thumb) thumb.click();"
                    );
                }
                AppCommand::CloseOverlay => {
                    let _ = document::eval("if (window.__rschan_close_inline_expand) window.__rschan_close_inline_expand();");
                    if *is_search_open.peek() {
                        is_search_open.set(false);
                    } else if expanded_image_idx.read().is_some() {
                        expanded_image_idx.set(None);
                    } else if *view_mode.read() != ContainerViewMode::All {
                        view_mode.set(ContainerViewMode::All);
                    }
                }
                _ => {}
            }
        }
    });

    // If user toggled to Dashboard view
    if *show_dashboard.read()
        && let Some(container_node) = tree.read().get_node(container_id).cloned()
    {
        return rsx! {
            div {
                class: "container-view-wrapper",
                div {
                    class: "container-subview-banner",
                    button {
                        class: "btn btn-primary btn-sm",
                        onclick: move |_| show_dashboard.set(false),
                        "← Back to Auto-Merged Threads ({child_threads.len()})"
                    }
                }
                ContainerDashboard {
                    node: container_node,
                    tree: tree,
                    on_new_tab: on_new_tab,
                    on_new_container: on_new_container,
                }
            }
        };
    }

    rsx! {
        div {
            class: "container-merged-view",

            button {
                class: "btn-trigger-open-search",
                style: "display: none;",
                onclick: move |_| {
                    is_search_open.set(true);
                    let _ = document::eval("let el = document.querySelector('.tab-pane-container.is-active .bottom-search-input'); if (el) { el.focus(); el.select(); }");
                },
            }

            // Toolbar Header
            div {
                class: "thread-toolbar",
                div {
                    class: "toolbar-left",
                    span { class: "hero-icon", "📁" }
                    h1 { class: "thread-view-title", "{container_title}" }
                    span { class: "badge badge-primary", "Auto-merged {current_child_threads.len()} threads" }
                    span { class: "badge badge-info", "{all_items.len()} posts" }
                }

                div {
                    class: "toolbar-center",
                    div {
                        class: "view-mode-toggle-group",
                        button {
                            class: format!("mode-btn {}", if *view_mode.read() == ContainerViewMode::All { "active" } else { "" }),
                            title: "View all merged posts sequentially",
                            onclick: move |_| view_mode.set(ContainerViewMode::All),
                            "All Posts"
                        }
                        button {
                            class: format!("mode-btn {}", if *view_mode.read() == ContainerViewMode::ImagesOnly { "active" } else { "" }),
                            title: "View just posts with images (i)",
                            onclick: move |_| view_mode.set(ContainerViewMode::ImagesOnly),
                            "📷 Images Only (i)"
                        }
                        button {
                            class: format!("mode-btn {}", if *view_mode.read() == ContainerViewMode::Gallery { "active" } else { "" }),
                            title: "View all images like a gallery grid (v)",
                            onclick: move |_| view_mode.set(ContainerViewMode::Gallery),
                            "🖼 Gallery (v)"
                        }
                    }
                }

                div {
                    class: "toolbar-right",
                    button {
                        class: "btn btn-secondary btn-sm",
                        title: "Switch to container dashboard and launcher",
                        onclick: move |_| show_dashboard.set(true),
                        "📊 Dashboard"
                    }
                    button {
                        class: "btn btn-secondary btn-sm",
                        title: "Refresh merged threads (r)",
                        onclick: move |_| {
                            let r = *refresh_counter.read();
                            refresh_counter.set(r + 1);
                        },
                        "🔄 Refresh"
                    }
                }
            }

            // Auto-merged Child Threads Bar
            div {
                class: "merged-threads-bar",
                span { class: "merged-label", "Merged Threads:" }
                for t in current_child_threads.iter() {
                    {
                        let tab_id = t.tab_id;
                        let b_code = t.board_code.clone();
                        let t_no = t.thread_no;
                        rsx! {
                            span {
                                class: "merged-pill",
                                title: "Click to jump to thread tab #{t_no} in sidebar",
                                onclick: move |_| tree.write().select_tab(tab_id),
                                "/{b_code}/ #{t_no} ↗"
                            }
                        }
                    }
                }
            }

            // Search filter
            div {
                class: "thread-search-bar",
                span { class: "search-icon", "🔍" }
                input {
                    class: "thread-search-input",
                    placeholder: "Search across all merged threads...",
                    value: "{search_filter}",
                    oninput: move |e| search_filter.set(e.value()),
                }
                if !search_filter.read().is_empty() {
                    button {
                        class: "search-clear-btn",
                        onclick: move |_| search_filter.set(String::new()),
                        "×"
                    }
                }
            }

            // Content Area
            if merged_data.is_none() {
                div {
                    class: "board-loading-state",
                    div { class: "loading-spinner" }
                    p { "Auto-merging {current_child_threads.len()} child threads..." }
                }
            } else if *view_mode.read() == ContainerViewMode::Gallery {
                ContainerGalleryView {
                    items: gallery_items.clone(),
                    site: site_config.clone(),
                    storage_dir: settings.read().storage_directory.clone(),
                    on_select: move |idx| expanded_image_idx.set(Some(idx)),
                }
            } else {
                {
                    let curr_focused_idx = *focused_post_idx.read();
                    rsx! {
                        div {
                            class: "thread-posts-stream",
                            for (idx, item) in filtered_items.iter().enumerate() {
                                MergedSinglePostCard {
                                    key: "{item.board_code}-{item.thread_no}-{item.post.no}-{idx}",
                                    container_id: container_id,
                                    item: item.clone(),
                                    site: site_config.clone(),
                                    storage_dir: settings.read().storage_directory.clone(),
                                    is_focused: idx == curr_focused_idx,
                                    backlinks: backlinks.read().get(&item.post.no).cloned().unwrap_or_default(),
                                    on_focus: move |_| { *focused_post_idx.write() = idx; },
                                    on_expand_image: {
                                        let post_no = item.post.no;
                                        let gal = gallery_items.clone();
                                        move |_| {
                                            if let Some(pos) = gal.iter().position(|i| i.post.no == post_no) {
                                                expanded_image_idx.set(Some(pos));
                                            }
                                        }
                                    },
                                }
                            }
                        }
                    }
                }
            }

            // Lightbox Modal
            if let Some(idx) = *expanded_image_idx.read() {
                if idx < gallery_items.len() {
                    {
                        let active_item = &gallery_items[idx];
                        let full_url = active_item
                            .post
                            .local_or_remote_image_url(&site_config, &active_item.board_code, active_item.thread_no, &settings.read().storage_directory)
                            .unwrap_or_default();
                        let fname = active_item.post.filename.clone().unwrap_or_else(|| "image".to_string());
                        let ext = active_item.post.ext.clone().unwrap_or_default();
                        let fullname = format!("{}{}", fname, ext);
                        let dim = format!("{}x{}", active_item.post.w.unwrap_or(0), active_item.post.h.unwrap_or(0));
                        let size_str = format_filesize(active_item.post.fsize.unwrap_or(0));

                        rsx! {
                            div {
                                class: "lightbox-backdrop",
                                onclick: move |_| expanded_image_idx.set(None),
                                div {
                                    class: "lightbox-content",
                                    onclick: move |e| e.stop_propagation(),
                                    div {
                                        class: "lightbox-header",
                                        span { class: "lightbox-title", "/{active_item.board_code}/ — {fullname} ({dim}, {size_str}) — Image {idx + 1} of {total_gallery}" }
                                        div {
                                            class: "lightbox-nav-controls",
                                            button {
                                                class: "btn btn-secondary btn-sm",
                                                disabled: idx == 0,
                                                onclick: move |_| {
                                                    if idx > 0 { expanded_image_idx.set(Some(idx - 1)); }
                                                },
                                                "◀ Prev"
                                            }
                                            button {
                                                class: "btn btn-secondary btn-sm",
                                                disabled: idx + 1 >= total_gallery,
                                                onclick: move |_| {
                                                    if idx + 1 < total_gallery { expanded_image_idx.set(Some(idx + 1)); }
                                                },
                                                "Next ▶"
                                            }
                                            button {
                                                class: "btn-close",
                                                onclick: move |_| expanded_image_idx.set(None),
                                                "×"
                                            }
                                        }
                                    }
                                    div {
                                        class: "lightbox-body",
                                        if active_item.post.is_video() {
                                            video {
                                                src: "{crate::model::api::to_media_stream_url(&full_url)}",
                                                class: "lightbox-video",
                                                controls: true,
                                                autoplay: true,
                                                playsinline: true,
                                                onmounted: move |_| {
                                                    let _ = document::eval("let v = document.querySelector('.lightbox-video'); if (v && window.__rschan_attach_video_loop_guard) window.__rschan_attach_video_loop_guard(v);");
                                                },
                                            }
                                        } else {
                                            img {
                                                src: "{full_url}",
                                                class: "lightbox-img",
                                                alt: "{fullname}",
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Bottom Search Bar
            if *is_search_open.read() {
                {
                    let matching_for_bar = matching_item_indices.clone();
                    let items_for_bar = filtered_items.clone();
                    let matching_for_bar_prev = matching_item_indices.clone();
                    let items_for_bar_prev = filtered_items.clone();
                    rsx! {
                        BottomSearchBar {
                            query: search_query,
                            match_count: matching_item_indices.len(),
                            current_match_idx: current_match_idx,
                            on_next: move |_| jump_to_next_item_match(&matching_for_bar, active_match_idx, focused_post_idx, &items_for_bar),
                            on_prev: move |_| jump_to_prev_item_match(&matching_for_bar_prev, active_match_idx, focused_post_idx, &items_for_bar_prev),
                            on_close: move |_| is_search_open.set(false),
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn MergedSinglePostCard(
    container_id: TabId,
    item: MergedPostItem,
    site: ChanSite,
    storage_dir: std::path::PathBuf,
    is_focused: bool,
    backlinks: Vec<u64>,
    on_focus: EventHandler<()>,
    on_expand_image: EventHandler<()>,
) -> Element {
    let post_no = item.post.no;
    let card_class = format!(
        "post-card {} {} {}",
        if item.post.is_op() { "is-op" } else { "is-reply" },
        if is_focused { "is-focused" } else { "" },
        if item.post.is_deleted() { "is-deleted-post" } else { "" },
    );
    let card_id = format!("post-{}", post_no);
    let thumb_id = format!("thumb-{}", post_no);

    rsx! {
        article {
            class: "{card_class}",
            id: "{card_id}",
            onclick: {
                let p_no = post_no;
                move |_| {
                    on_focus.call(());
                    let script = format!(
                        "let card = document.querySelector('.tab-pane-container.is-active #post-{}') || document.getElementById('post-{}'); if (card && window.__rschan_focus_card) window.__rschan_focus_card(card);",
                        p_no, p_no
                    );
                    let _ = document::eval(&script);
                }
            },

            // Post Header with Originating Thread Tag
            div {
                class: "post-header",
                span { class: "badge badge-primary", "/{item.board_code}/ #{item.thread_no}" }
                span { class: "post-no-badge", "#{item.post.no}" }
                if item.post.is_op() {
                    span { class: "badge badge-info", "OP" }
                }
                if item.post.is_sticky() {
                    span { class: "badge badge-warning", "📌 Sticky" }
                }
                if item.post.is_deleted() {
                    span { class: "badge badge-danger post-deleted-badge", "🗑 Deleted" }
                }
                if let Some(flag_src) = item.post.local_flag_url(&storage_dir) {
                    img {
                        class: "country-flag-icon",
                        src: "{flag_src}",
                        title: item.post.country_name.as_deref().unwrap_or(""),
                        alt: "flag",
                        loading: "eager",
                    }
                }
                span { class: "post-author", "{item.post.clean_name()}" }
                if let Some(trip) = &item.post.trip {
                    span { class: "post-tripcode", "{trip}" }
                }
                if let Some(poster_id) = &item.post.id {
                    span { class: "post-user-id", "ID: {poster_id}" }
                }
                if let Some(now) = &item.post.now {
                    span { class: "post-date-time", "{now}" }
                }
            }

            // Subject Line
            if let Some(sub) = item.post.clean_sub() {
                h3 { class: "post-subject-line", "{sub}" }
            }

            // Content Layout
            div {
                class: "post-content-layout",
                if item.post.has_file() {
                    {
                        let thumb_url = item.post.local_or_remote_thumbnail_url(&site, &item.board_code, item.thread_no, &storage_dir);
                        let full_url = item.post.local_or_remote_image_url(&site, &item.board_code, item.thread_no, &storage_dir);
                        let fname = item.post.clean_filename().unwrap_or_else(|| "file".to_string());
                        let ext = item.post.ext.clone().unwrap_or_default();
                        let fullname = format!("{}{}", fname, ext);
                        let dim = format!("{}x{}", item.post.w.unwrap_or(0), item.post.h.unwrap_or(0));
                        let size_str = format_filesize(item.post.fsize.unwrap_or(0));

                        rsx! {
                            div {
                                class: "post-file-box",
                                div {
                                    class: "file-meta-line",
                                    style: "cursor: pointer;",
                                    onclick: {
                                        let p_no = post_no;
                                        let b = item.board_code.clone();
                                        let t = item.thread_no;
                                        let dir = storage_dir.clone();
                                        let s = site.clone();
                                        let post_c = item.post.clone();
                                        move |e| {
                                            e.stop_propagation();
                                            if post_c.has_file() {
                                                let b = b.clone();
                                                let dir = dir.clone();
                                                let s = s.clone();
                                                let post = post_c.clone();
                                                tokio::spawn(async move {
                                                    let client = ChanClient::new(s.clone());
                                                    if let Some(orig_url) = post.image_url(&s, &b) {
                                                        let ext = post.ext.clone().unwrap_or_else(|| ".jpg".to_string());
                                                        let clean_ext = if ext.starts_with('.') { ext } else { format!(".{}", ext) };
                                                        let orig_fname = format!("{}{}", post.tim.unwrap_or(post.no), clean_ext);
                                                        let _ = client.download_and_save_original(&b, t, &orig_url, &orig_fname, &dir).await;
                                                    }
                                                });
                                            }
                                            let script = format!(
                                                "let target = document.querySelector('.tab-pane-container.is-active #thumb-{} .file-thumbnail') || document.querySelector('#thumb-{} .file-thumbnail'); if (target && window.__rschan_toggle_inline_expand_img) window.__rschan_toggle_inline_expand_img(target);",
                                                p_no, p_no
                                            );
                                            let _ = document::eval(&script);
                                        }
                                    },
                                    span { class: "file-name-label", title: "{fullname}", "{fullname}" }
                                    span { class: "file-dimensions", "({dim}, {size_str})" }
                                }
                                div {
                                    class: "file-thumb-container",
                                    id: "{thumb_id}",
                                    onclick: {
                                        let p_no = post_no;
                                        let b = item.board_code.clone();
                                        let t = item.thread_no;
                                        let dir = storage_dir.clone();
                                        let s = site.clone();
                                        let post_c = item.post.clone();
                                        move |e| {
                                            e.stop_propagation();
                                            if post_c.has_file() {
                                                let b = b.clone();
                                                let dir = dir.clone();
                                                let s = s.clone();
                                                let post = post_c.clone();
                                                tokio::spawn(async move {
                                                    let client = ChanClient::new(s.clone());
                                                    if let Some(orig_url) = post.image_url(&s, &b) {
                                                        let ext = post.ext.clone().unwrap_or_else(|| ".jpg".to_string());
                                                        let clean_ext = if ext.starts_with('.') { ext } else { format!(".{}", ext) };
                                                        let orig_fname = format!("{}{}", post.tim.unwrap_or(post.no), clean_ext);
                                                        let _ = client.download_and_save_original(&b, t, &orig_url, &orig_fname, &dir).await;
                                                    }
                                                });
                                            }
                                            let script = format!(
                                                "let target = document.querySelector('.tab-pane-container.is-active #thumb-{} .file-thumbnail') || document.querySelector('#thumb-{} .file-thumbnail'); if (target && window.__rschan_toggle_inline_expand_img) window.__rschan_toggle_inline_expand_img(target);",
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
                                            "data-is-video": if item.post.is_video() { "true" } else { "false" },
                                            alt: "{fullname}",
                                            loading: "eager",
                                        }
                                    }
                                    if item.post.is_video() {
                                        span {
                                            class: "video-tag-overlay",
                                            if item.post.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".mp4")).unwrap_or(false) {
                                                "▶ MP4"
                                            } else {
                                                "▶ WEBM"
                                            }
                                        }
                                    }
                                    if item.post.is_spoiler() {
                                        span { class: "spoiler-tag-overlay", "SPOILER" }
                                    }
                                }
                            }
                        }
                    }
                }

                div {
                    class: "post-comment-body",
                    FormattedComment { comment: item.post.com.clone().unwrap_or_default() }
                }
            }

            // Reply Backlinks
            if !backlinks.is_empty() {
                div {
                    class: "post-backlinks-bar",
                    span { class: "backlinks-label", "Replies:" }
                    for reply_no in backlinks {
                        span {
                            class: "backlink-tag",
                            title: "Jump to reply >>{reply_no}",
                            onclick: move |e| {
                                e.stop_propagation();
                                scroll_post_into_view(reply_no);
                                highlight_post(reply_no);
                            },
                            ">> {reply_no}"
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn ContainerGalleryView(
    items: Vec<MergedPostItem>,
    site: ChanSite,
    storage_dir: std::path::PathBuf,
    on_select: EventHandler<usize>,
) -> Element {
    if items.is_empty() {
        return rsx! {
            div {
                class: "board-empty-results",
                p { "No images found across merged child threads." }
            }
        };
    }

    rsx! {
        div {
            class: "gallery-grid",
            for (idx, item) in items.iter().enumerate() {
                {
                    let thumb_url = item.post.local_or_remote_thumbnail_url(&site, &item.board_code, item.thread_no, &storage_dir);
                    let fname = item.post.filename.clone().unwrap_or_else(|| "image".to_string());
                    let ext = item.post.ext.clone().unwrap_or_default();
                    let fullname = format!("{}{}", fname, ext);
                    let dim = format!("{}x{}", item.post.w.unwrap_or(0), item.post.h.unwrap_or(0));
                    let size_str = format_filesize(item.post.fsize.unwrap_or(0));

                    rsx! {
                        div {
                            class: "gallery-item-card",
                            onclick: move |_| on_select.call(idx),
                            div {
                                class: "gallery-thumb-wrapper",
                                if let Some(src) = thumb_url {
                                    img {
                                        class: "gallery-thumb-img",
                                        src: "{src}",
                                        alt: "{fullname}",
                                        loading: "eager",
                                    }
                                }
                                if item.post.is_spoiler() {
                                    span { class: "spoiler-tag-overlay", "SPOILER" }
                                }
                            }
                            div {
                                class: "gallery-meta",
                                span { class: "gallery-filename", "{fullname}" }
                                span { class: "gallery-dimensions", "{dim} • {size_str}" }
                                span { class: "gallery-post-no", "/{item.board_code}/ #{item.post.no}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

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
                    {
                        let quote_str = line.trim().trim_start_matches(">>").chars().take_while(|c| c.is_ascii_digit()).collect::<String>();
                        rsx! {
                            p {
                                class: "comment-line quotelink",
                                title: "Scroll to >>{quote_str}",
                                onclick: move |e| {
                                    e.stop_propagation();
                                    if let Ok(num) = quote_str.parse::<u64>() {
                                        scroll_post_into_view(num);
                                        highlight_post(num);
                                    }
                                },
                                "{line}"
                            }
                        }
                    }
                } else {
                    p { class: "comment-line", "{line}" }
                }
            }
        }
    }
}

fn focus_and_scroll_post(post_no: u64) {
    let script = format!(
        "let card = document.querySelector('.tab-pane-container.is-active #post-{}') || document.getElementById('post-{}'); \
         if (card) {{ \
             if (window.__rschan_focus_card) window.__rschan_focus_card(card); \
             if (window.__rschan_scroll_card_into_view) window.__rschan_scroll_card_into_view(card, 'auto'); \
             else card.scrollIntoView({{ behavior: 'auto', block: 'nearest' }}); \
         }}",
        post_no, post_no
    );
    let _ = document::eval(&script);
}

fn scroll_post_into_view(post_no: u64) {
    focus_and_scroll_post(post_no);
}

fn jump_to_item_match_idx(
    matching: &[usize],
    target_m_idx: usize,
    mut active_match_idx: Signal<Option<usize>>,
    mut focused_idx: Signal<usize>,
    items: &[MergedPostItem],
) {
    if matching.is_empty() || items.is_empty() || target_m_idx >= matching.len() {
        return;
    }
    active_match_idx.set(Some(target_m_idx));
    let target_item_idx = matching[target_m_idx];
    if let Ok(mut w) = focused_idx.try_write() {
        *w = target_item_idx;
    }
    if let Some(item) = items.get(target_item_idx) {
        scroll_post_into_view(item.post.no);
    }
}

fn jump_to_next_item_match(
    matching: &[usize],
    active_match_idx: Signal<Option<usize>>,
    focused_idx: Signal<usize>,
    items: &[MergedPostItem],
) {
    if matching.is_empty() || items.is_empty() {
        return;
    }
    let next_m_idx = match *active_match_idx.peek() {
        Some(curr_m) => (curr_m + 1) % matching.len(),
        None => 0,
    };
    jump_to_item_match_idx(matching, next_m_idx, active_match_idx, focused_idx, items);
}

fn jump_to_prev_item_match(
    matching: &[usize],
    active_match_idx: Signal<Option<usize>>,
    focused_idx: Signal<usize>,
    items: &[MergedPostItem],
) {
    if matching.is_empty() || items.is_empty() {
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
    jump_to_item_match_idx(matching, prev_m_idx, active_match_idx, focused_idx, items);
}

fn highlight_post(post_no: u64) {
    let script = format!(
        "let el = document.querySelector('.tab-pane-container.is-active #post-{}') || document.getElementById('post-{}'); \
         if (el) {{ \
             el.classList.add('is-highlighted'); \
             setTimeout(() => el.classList.remove('is-highlighted'), 1800); \
         }}",
        post_no, post_no
    );
    let _ = document::eval(&script);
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
