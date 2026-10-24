use dioxus::prelude::*;
use crate::components::search_bar::BottomSearchBar;
use crate::model::api::client::ChanClient;
use crate::model::api::endpoint::ChanSite;
use crate::model::api::post::Post;
use crate::model::command::{AppCommand, CommandEvent};
use crate::model::settings::AppSettings;
use crate::model::tab::{TabId, TabKind, TabTree};
use std::collections::{HashMap, HashSet};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadViewMode {
    All,
    ImagesOnly,
    Gallery,
}

#[derive(Clone, Copy)]
struct ThreadRefreshContext {
    pub is_refreshing: Signal<bool>,
    pub current_board: Signal<String>,
    pub current_thread_no: Signal<u64>,
    pub settings: Signal<AppSettings>,
    pub incremental_posts: Signal<Vec<Post>>,
    pub known_post_ids: Signal<HashSet<u64>>,
    pub new_posts_badge: Signal<usize>,
    pub focused_post_idx: Signal<usize>,
    pub filtered_posts_sig: Signal<Vec<Post>>,
    pub tab_id: TabId,
    pub tree: Signal<TabTree>,
}

fn trigger_incremental_refresh(mut ctx: ThreadRefreshContext) {
    if *ctx.is_refreshing.read() {
        return;
    }
    *ctx.is_refreshing.write() = true;
    let b = ctx.current_board.read().clone();
    let t_no = *ctx.current_thread_no.read();
    let dir = ctx.settings.read().storage_directory.clone();
    let tab_id = ctx.tab_id;
    let is_tab_active = ctx.tree.read().active_tab_id == Some(tab_id);

    let current_total = ctx.filtered_posts_sig.peek().len();
    let current_focused = *ctx.focused_post_idx.peek();
    let was_at_last_post = is_tab_active && current_total > 0 && current_focused + 1 >= current_total;

    if is_tab_active {
        // Check if scroll wheel is at the bottom OR last post is selected in the DOM before refresh starts
        let _ = document::eval("if (window.__rschan_prepare_refresh) window.__rschan_prepare_refresh();");
    }

    spawn(async move {
        let client = ChanClient::new(ChanSite::four_chan());
        if let Ok(updated_thread) = client.refresh_thread(&b, t_no, Some(&dir)).await {
            let mut current_inc = ctx.incremental_posts.read().clone();
            let mut added_count = 0;
            let mut updated_existing = false;
            for p in updated_thread.posts {
                if !ctx.known_post_ids.read().contains(&p.no) {
                    ctx.known_post_ids.write().insert(p.no);
                    current_inc.push(p);
                    added_count += 1;
                } else if p.is_deleted() {
                    if let Some(pos) = current_inc.iter().position(|x| x.no == p.no) {
                        current_inc[pos] = p;
                    } else {
                        current_inc.push(p);
                    }
                    updated_existing = true;
                }
            }

            let mut seen_inc = HashSet::new();
            current_inc.retain(|p| seen_inc.insert(p.no));

            if added_count > 0 || updated_existing {
                *ctx.incremental_posts.write() = current_inc.clone();
            }

            if added_count > 0 {
                let new_total = current_total + added_count;

                if is_tab_active {
                    if was_at_last_post && new_total > 0 {
                        // User is already at the bottom and auto-following: clear badge and update focus
                        *ctx.new_posts_badge.write() = 0;
                        if let Some(node) = ctx.tree.write().nodes.get_mut(&tab_id) {
                            node.unread_count = 0;
                        }
                        let new_last_idx = new_total.saturating_sub(1);
                        if let Ok(mut w) = ctx.focused_post_idx.try_write() {
                            *w = new_last_idx;
                        }

                        if let Some(last_p) = current_inc.last() {
                            let last_p_no = last_p.no;
                            let _ = document::eval(&format!(
                                "if (window.__rschan_scroll_to_bottom_post) window.__rschan_scroll_to_bottom_post({}, {});",
                                last_p_no, was_at_last_post
                            ));
                        } else {
                            let _ = document::eval(&format!(
                                "if (window.__rschan_scroll_to_bottom_post) window.__rschan_scroll_to_bottom_post(null, {});",
                                was_at_last_post
                            ));
                        }
                    } else {
                        // User is reading higher up in active thread: accumulate unread badge count!
                        let prev = *ctx.new_posts_badge.read();
                        *ctx.new_posts_badge.write() = prev + added_count;
                        if let Some(node) = ctx.tree.write().nodes.get_mut(&tab_id) {
                            node.unread_count += added_count;
                        }
                    }
                } else {
                    // Background tab: accumulate unread count and new posts badge!
                    let prev = *ctx.new_posts_badge.read();
                    *ctx.new_posts_badge.write() = prev + added_count;
                    if let Some(node) = ctx.tree.write().nodes.get_mut(&tab_id) {
                        node.unread_count += added_count;
                    }
                }
            } else if is_tab_active {
                // No new posts: strictly do NOT auto-follow or scroll
                let _ = document::eval("window.__rschan_follow_bottom_pending = false;");
            }
        } else if is_tab_active {
            // Refresh failed or unchanged: clear any pending auto-follow flag
            let _ = document::eval("window.__rschan_follow_bottom_pending = false;");
        }
        *ctx.is_refreshing.write() = false;
    });
}

#[component]
pub fn ThreadView(
    board_code: String,
    thread_no: u64,
    site: String,
    mut tree: Signal<TabTree>,
    tab_id: TabId,
    settings: Signal<AppSettings>,
) -> Element {
    let mut current_thread_no = use_signal(|| thread_no);
    let mut current_board = use_signal(|| board_code.clone());

    if *current_thread_no.read() != thread_no {
        current_thread_no.set(thread_no);
    }
    if *current_board.read() != board_code {
        current_board.set(board_code.clone());
    }

    let mut view_mode = use_signal(|| ThreadViewMode::All);
    let mut search_filter = use_signal(String::new);
    let mut is_search_open = use_signal(|| false);
    let search_query = use_signal(String::new);
    let active_match_idx = use_signal(|| None::<usize>);
    let mut expanded_image_idx = use_signal(|| None::<usize>); // index in gallery/images list
    let mut focused_post_idx = use_signal(|| 0usize);
    let mut filtered_posts_sig = use_signal(Vec::<Post>::new);
    let is_refreshing = use_signal(|| false);
    let mut auto_update_enabled = use_signal(|| settings.peek().auto_update_threads);
    let mut incremental_posts = use_signal(Vec::<Post>::new);
    let mut known_post_ids = use_signal(HashSet::<u64>::new);
    let mut new_posts_badge = use_signal(|| 0usize);
    let mut last_thread_key = use_signal(|| (board_code.clone(), thread_no));

    let cur_key = (board_code.clone(), thread_no);
    if *last_thread_key.read() != cur_key {
        last_thread_key.set(cur_key);
        incremental_posts.write().clear();
        known_post_ids.write().clear();
        *new_posts_badge.write() = 0;
    }

    let site_config = ChanSite::four_chan();

    let initial_thread = {
        let b = board_code.trim_matches('/').to_lowercase();
        let dir = settings.peek().storage_directory.clone();
        crate::model::api::client::load_thread_archive(&dir, &b, thread_no)
            .and_then(|text| crate::model::api::parse_thread(&text).ok())
            .or_else(|| {
                if thread_no == 110111460 || thread_no == 100000000 {
                    crate::model::api::parse_thread(crate::model::api::client::FIXTURE_THREAD).ok()
                } else {
                    None
                }
            })
            .map(Ok)
    };
    let mut thread_data = use_signal(|| initial_thread);

    let b_fetch = board_code.clone();
    let dir_fetch = settings.peek().storage_directory.clone();
    use_effect(move || {
        let b = b_fetch.clone();
        let t = *current_thread_no.read();
        let dir = dir_fetch.clone();
        spawn(async move {
            let client = ChanClient::new(ChanSite::four_chan());
            let res = client.fetch_thread(&b, t, Some(&dir)).await;
            thread_data.set(Some(res));
        });
    });

    let refresh_ctx = ThreadRefreshContext {
        is_refreshing,
        current_board,
        current_thread_no,
        settings,
        incremental_posts,
        known_post_ids,
        new_posts_badge,
        focused_post_idx,
        filtered_posts_sig,
        tab_id,
        tree,
    };

    // Periodic auto thread updater: fetches new replies every 30 seconds by default when enabled
    use_future(move || {
        let enabled_sig = auto_update_enabled;
        let settings_sig = settings;
        async move {
            loop {
                tokio::time::sleep(tokio::time::Duration::from_secs(30)).await;
                let is_on = *enabled_sig.read() && settings_sig.read().auto_update_threads;
                if is_on {
                    trigger_incremental_refresh(refresh_ctx);
                }
            }
        }
    });

    let thread_data_read = thread_data.read();

    if let Some(Ok(base_thread)) = &*thread_data_read {
        let mut ids = known_post_ids.write();
        for p in &base_thread.posts {
            ids.insert(p.no);
        }
        if let Some(op) = base_thread.op() {
            let current_title = tree.peek().get_node(tab_id).map(|n| n.title.clone()).unwrap_or_default();
            let generic_title = format!("/{}/ - #{}", board_code, thread_no);
            if current_title.is_empty()
                || current_title == "New tab"
                || current_title == generic_title
                || current_title == format!("Thread #{}", thread_no)
            {
                let new_title = format!("/{}/ - {}", board_code, op.tab_title(36));
                if current_title != new_title {
                    tree.write().rename_tab(tab_id, new_title);
                }
            }
        }
    }

    // Base posts + incrementally appended/updated posts (preserves DOM and scroll position)
    let all_posts: Vec<Post> = match &*thread_data_read {
        Some(Ok(thread)) => {
            let mut posts_map: HashMap<u64, Post> = thread.posts.iter().map(|p| (p.no, p.clone())).collect();
            for p in incremental_posts.read().iter() {
                posts_map.insert(p.no, p.clone());
            }
            let mut posts: Vec<Post> = posts_map.into_values().collect();
            posts.sort_by_key(|p| p.no);
            posts
        }
        _ => Vec::new(),
    };

    // Pre-calculate reply backlinks with use_memo so it recalculates on append
    let post_list_for_backlinks = all_posts.clone();
    let backlinks = use_memo(move || {
        let mut map: HashMap<u64, Vec<u64>> = HashMap::new();
        for post in &post_list_for_backlinks {
            for quoted_no in post.extract_reply_quotes() {
                map.entry(quoted_no).or_default().push(post.no);
            }
        }
        map
    });

    // Filter posts according to active view mode & search query
    let query = search_filter.read().trim().to_lowercase();
    let filtered_posts: Vec<Post> = all_posts
        .iter()
        .filter(|p| {
            // Images only filter (FEATURES.md 5.3)
            if *view_mode.read() == ThreadViewMode::ImagesOnly && !p.has_file() {
                return false;
            }
            if query.is_empty() {
                return true;
            }
            let sub_match = p.clean_sub().unwrap_or_default().to_lowercase().contains(&query);
            let com_match = p.clean_com().unwrap_or_default().to_lowercase().contains(&query);
            let name_match = p.clean_name().to_lowercase().contains(&query);
            let no_match = p.no.to_string().contains(&query);
            sub_match || com_match || name_match || no_match
        })
        .cloned()
        .collect();

    // Collect all images for Gallery Mode (FEATURES.md 5.4)
    let gallery_images: Vec<Post> = all_posts.iter().filter(|p| p.has_file()).cloned().collect();
    let total_gallery = gallery_images.len();

    // Matching post indices for bottom search bar
    let matching_post_indices: Vec<usize> = {
        let q = search_query.read().trim().to_lowercase();
        if q.is_empty() {
            Vec::new()
        } else {
            filtered_posts
                .iter()
                .enumerate()
                .filter(|(_, p)| {
                    let no_match = p.no.to_string().contains(&q);
                    let sub_match = p.clean_sub().unwrap_or_default().to_lowercase().contains(&q);
                    let com_match = p.clean_com().unwrap_or_default().to_lowercase().contains(&q);
                    let name_match = p.clean_name().to_lowercase().contains(&q);
                    let file_match = p.clean_filename().unwrap_or_default().to_lowercase().contains(&q);
                    no_match || sub_match || com_match || name_match || file_match
                })
                .map(|(i, _)| i)
                .collect()
        }
    };

    let current_match_idx = if matching_post_indices.is_empty() {
        None
    } else if let Some(m_idx) = *active_match_idx.read() {
        if m_idx < matching_post_indices.len() {
            Some(m_idx)
        } else {
            Some(0)
        }
    } else {
        Some(0)
    };

    let command_bus = try_use_context::<Signal<Option<CommandEvent>>>();
    let mut last_cmd_id = use_signal(|| 0u64);

    filtered_posts_sig.set(filtered_posts.clone());

    let cmd_posts = all_posts.clone();
    let cmd_filtered = filtered_posts.clone();
    let cmd_board = board_code.clone();
    let cmd_site = site_config.clone();

    // React to commands dispatched from the application root specifically for this active tab
    use_effect(move || {
        if let Some(bus) = command_bus
            && let Some(event) = *bus.read()
            && event.id != *last_cmd_id.peek()
            && (event.target_tab_id == Some(tab_id) || event.target_tab_id.is_none())
        {
            *last_cmd_id.write() = event.id;
            let current_posts = filtered_posts_sig.peek().clone();
            let raw_q = search_query.peek().trim().to_string();
            let q = if !raw_q.is_empty() {
                raw_q.to_lowercase()
            } else {
                search_filter.peek().trim().to_lowercase()
            };
            let current_matching: Vec<usize> = if q.is_empty() {
                Vec::new()
            } else {
                current_posts
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| {
                        let no_match = p.no.to_string().contains(&q);
                        let sub_match = p.clean_sub().unwrap_or_default().to_lowercase().contains(&q);
                        let com_match = p.clean_com().unwrap_or_default().to_lowercase().contains(&q);
                        let name_match = p.clean_name().to_lowercase().contains(&q);
                        let file_match = p.clean_filename().unwrap_or_default().to_lowercase().contains(&q);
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
                    jump_to_next_match(&current_matching, active_match_idx, focused_post_idx, &current_posts);
                }
                AppCommand::FindPrev => {
                    jump_to_prev_match(&current_matching, active_match_idx, focused_post_idx, &current_posts);
                }
                AppCommand::NavigateNext => {
                    let curr = *focused_post_idx.read();
                    let total = cmd_filtered.len();
                    if total > 0 && curr + 1 < total {
                        let next = curr + 1;
                        focused_post_idx.set(next);
                        if next + 1 >= total {
                            *new_posts_badge.write() = 0;
                            if let Some(node) = tree.write().nodes.get_mut(&tab_id) {
                                node.unread_count = 0;
                            }
                        }
                    }
                    let _ = document::eval("if (window.__rschan_navigate_next) window.__rschan_navigate_next();");
                }
                AppCommand::NavigatePrev => {
                    let curr = *focused_post_idx.read();
                    if curr > 0 {
                        focused_post_idx.set(curr - 1);
                    }
                    let _ = document::eval("if (window.__rschan_navigate_prev) window.__rschan_navigate_prev();");
                }
                AppCommand::NavigateTop => {
                    focused_post_idx.set(0);
                    let _ = document::eval("if (window.__rschan_navigate_top) window.__rschan_navigate_top();");
                }
                AppCommand::NavigateBottom => {
                    focused_post_idx.set(cmd_filtered.len().saturating_sub(1));
                    *new_posts_badge.write() = 0;
                    if let Some(node) = tree.write().nodes.get_mut(&tab_id) {
                        node.unread_count = 0;
                    }
                    let _ = document::eval("if (window.__rschan_navigate_bottom) window.__rschan_navigate_bottom();");
                }
                AppCommand::ToggleImagesOnly => {
                    let next = match *view_mode.read() {
                        ThreadViewMode::ImagesOnly => ThreadViewMode::All,
                        _ => ThreadViewMode::ImagesOnly,
                    };
                    view_mode.set(next);
                }
                AppCommand::ToggleGallery => {
                    let next = match *view_mode.read() {
                        ThreadViewMode::Gallery => ThreadViewMode::All,
                        _ => ThreadViewMode::Gallery,
                    };
                    view_mode.set(next);
                }
                AppCommand::RefreshView => {
                    trigger_incremental_refresh(refresh_ctx);
                }
                AppCommand::ToggleAutoUpdate => {
                    let curr = *auto_update_enabled.read();
                    auto_update_enabled.set(!curr);
                }
                AppCommand::OpenSelected | AppCommand::ToggleInlineExpand => {
                    let _ = document::eval("if (window.__rschan_toggle_inline_expand) window.__rschan_toggle_inline_expand();");
                    let target_idx = *focused_post_idx.read();
                    if let Some(post) = cmd_filtered.get(target_idx)
                        && post.has_file()
                    {
                        let client = ChanClient::new(ChanSite::four_chan());
                        let b = cmd_board.clone();
                        let t_no = thread_no;
                        let dir = settings.read().storage_directory.clone();
                        let site = cmd_site.clone();
                        let p = post.clone();
                        tokio::spawn(async move {
                            if let Some(t_url) = p.thumbnail_url(&site, &b) {
                                let fname = format!("{}s.jpg", p.tim.unwrap_or(p.no));
                                let _ = client.download_and_save_thumbnail(&b, t_no, &t_url, &fname, &dir).await;
                            }
                            if let Some(full_url) = p.image_url(&site, &b) {
                                let clean_ext = p.ext.clone().unwrap_or_default();
                                let fname = format!("{}{}", p.tim.unwrap_or(p.no), clean_ext);
                                let _ = client.download_and_save_original(&b, t_no, &full_url, &fname, &dir).await;
                            }
                        });
                    }
                }
                AppCommand::ToggleAllInlineExpand => {
                    let _ = document::eval("if (window.__rschan_toggle_all_inline_expand) window.__rschan_toggle_all_inline_expand();");
                    let client = ChanClient::new(ChanSite::four_chan());
                    let b = cmd_board.clone();
                    let t_no = thread_no;
                    let dir = settings.read().storage_directory.clone();
                    let posts = cmd_posts.clone();
                    let site = cmd_site.clone();
                    tokio::spawn(async move {
                        for p in posts {
                            if p.has_file() {
                                if let Some(t_url) = p.thumbnail_url(&site, &b) {
                                    let fname = format!("{}s.jpg", p.tim.unwrap_or(p.no));
                                    let _ = client.download_and_save_thumbnail(&b, t_no, &t_url, &fname, &dir).await;
                                }
                                if let Some(full_url) = p.image_url(&site, &b) {
                                    let clean_ext = p.ext.clone().unwrap_or_default();
                                    let fname = format!("{}{}", p.tim.unwrap_or(p.no), clean_ext);
                                    let _ = client.download_and_save_original(&b, t_no, &full_url, &fname, &dir).await;
                                }
                                tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                            }
                        }
                    });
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
                    } else if *view_mode.read() != ThreadViewMode::All {
                        view_mode.set(ThreadViewMode::All);
                    }
                }
                _ => {}
            }
        }
    });

    // Automatically download thumbnails and original media from remote API endpoint into local storage for local viewing
    let posts_for_thumbs = all_posts.clone();
    let b_for_thumbs = board_code.clone();
    let t_for_thumbs = thread_no;
    let dir_for_thumbs = settings.read().storage_directory.clone();
    let site_for_thumbs = site_config.clone();
    use_effect(move || {
        let posts = posts_for_thumbs.clone();
        let b = b_for_thumbs.clone();
        let t = t_for_thumbs;
        let dir = dir_for_thumbs.clone();
        let site = site_for_thumbs.clone();
        tokio::spawn(async move {
            let client = ChanClient::new(site.clone());
            for p in posts {
                if p.has_file() {
                    let tim = p.tim.unwrap_or(p.no);

                    // 1. Download thumbnail
                    let fname = format!("{}s.jpg", tim);
                    let thumb_path = crate::model::api::client::thread_thumbnails_dir(&dir, &b, t).join(&fname);
                    if !crate::model::api::client::is_real_media_file(&thumb_path)
                        && let Some(t_url) = p.thumbnail_url(&site, &b)
                    {
                        let _ = client.download_and_save_thumbnail(&b, t, &t_url, &fname, &dir).await;
                    }

                    // Original images are only downloaded on-demand if expanded.
                }
            }
        });
    });

    let title_board = board_code.clone();

    rsx! {
        div {
            class: "thread-view-container",

            button {
                class: "btn-trigger-open-search",
                style: "display: none;",
                onclick: move |_| {
                    is_search_open.set(true);
                    let _ = document::eval("let el = document.querySelector('.tab-pane-container.is-active .bottom-search-input'); if (el) { el.focus(); el.select(); }");
                },
            }

            button {
                class: "btn-select-last-post",
                style: "display: none;",
                onclick: move |_| {
                    let total = filtered_posts_sig.peek().len();
                    if total > 0 {
                        let last_idx = total - 1;
                        if let Ok(mut w) = focused_post_idx.try_write() {
                            *w = last_idx;
                        }
                    }
                },
            }

            // Thread Toolbar
            div {
                class: "thread-toolbar",
                div {
                    class: "toolbar-left",
                    button {
                        class: "btn btn-secondary btn-sm",
                        title: "Back to board index",
                        onclick: {
                            let b = board_code.clone();
                            let s = site.clone();
                            move |_| {
                                tree.write().add_tab(
                                    None,
                                    format!("/{}/ - Board", b),
                                    TabKind::board(b.clone(), s.clone()),
                                );
                            }
                        },
                        "← /{title_board}/"
                    }
                    h1 { class: "thread-view-title", "Thread #{thread_no}" }
                    span { class: "badge badge-primary", "{all_posts.len()} posts" }
                    span { class: "badge badge-info", "{gallery_images.len()} images" }
                }

                // View Mode Toggles (FEATURES.md 5.3 & 5.4)
                div {
                    class: "toolbar-center",
                    div {
                        class: "view-mode-toggle-group",
                        button {
                            class: format!("mode-btn {}", if *view_mode.read() == ThreadViewMode::All { "active" } else { "" }),
                            title: "View all posts sequentially",
                            onclick: move |_| view_mode.set(ThreadViewMode::All),
                            "All Posts"
                        }
                        button {
                            class: format!("mode-btn {}", if *view_mode.read() == ThreadViewMode::ImagesOnly { "active" } else { "" }),
                            title: "View just posts with images (i)",
                            onclick: move |_| view_mode.set(ThreadViewMode::ImagesOnly),
                            "📷 Images Only (i)"
                        }
                        button {
                            class: format!("mode-btn {}", if *view_mode.read() == ThreadViewMode::Gallery { "active" } else { "" }),
                            title: "View all images like a gallery grid (v)",
                            onclick: move |_| view_mode.set(ThreadViewMode::Gallery),
                            "🖼 Gallery (v)"
                        }
                    }
                }

                // Actions: Refresh
                div {
                    class: "toolbar-right",
                    button {
                        class: format!("btn btn-secondary btn-sm {}", if *is_refreshing.read() { "is-loading" } else { "" }),
                        title: "Fetch new replies (r)",
                        onclick: move |_| {
                            trigger_incremental_refresh(refresh_ctx);
                        },
                        if *is_refreshing.read() {
                            "🔄 Fetching..."
                        } else {
                            "🔄 Refresh (r)"
                        }
                    }
                    button {
                        class: format!(
                            "btn btn-sm {}",
                            if *auto_update_enabled.read() {
                                "btn-success"
                            } else {
                                "btn-secondary"
                            }
                        ),
                        title: "Toggle automatic thread updates every 30 seconds (u)",
                        onclick: move |_| {
                            let curr = *auto_update_enabled.read();
                            auto_update_enabled.set(!curr);
                        },
                        if *auto_update_enabled.read() {
                            "⏱ Auto (30s): ON"
                        } else {
                            "⏱ Auto (30s): OFF"
                        }
                    }
                    if *new_posts_badge.read() > 0 {
                        button {
                            class: "badge badge-success btn-new-posts-badge",
                            style: "cursor: pointer; border: none;",
                            title: "Jump to new unread posts and clear badge",
                            onclick: {
                                let total = all_posts.len();
                                move |_| {
                                    *new_posts_badge.write() = 0;
                                    if let Some(node) = tree.write().nodes.get_mut(&tab_id) {
                                        node.unread_count = 0;
                                    }
                                    if total > 0 {
                                        let last_idx = total - 1;
                                        *focused_post_idx.write() = last_idx;
                                        let _ = document::eval("if (window.__rschan_navigate_bottom) window.__rschan_navigate_bottom(); \
                                                               if (window.__rschan_scroll_to_bottom_post) window.__rschan_scroll_to_bottom_post(null, true);");
                                    }
                                }
                            },
                            "▼ +{*new_posts_badge.read()} new"
                        }
                    }
                    button {
                        class: "btn btn-secondary btn-sm",
                        title: "Download and save all images & videos for this thread into its archive folder",
                        onclick: {
                            let b = board_code.clone();
                            let t_no = thread_no;
                            let dir = settings.read().storage_directory.clone();
                            let posts = all_posts.clone();
                            let site = site_config.clone();
                            move |_| {
                                let b = b.clone();
                                let dir = dir.clone();
                                let site = site.clone();
                                let posts = posts.clone();
                                tokio::spawn(async move {
                                    let client = ChanClient::new(ChanSite::four_chan());
                                    for p in posts {
                                        if p.has_file() {
                                            if let Some(t_url) = p.thumbnail_url(&site, &b) {
                                                let fname = format!("{}s.jpg", p.tim.unwrap_or(p.no));
                                                let _ = client.download_and_save_thumbnail(&b, t_no, &t_url, &fname, &dir).await;
                                            }
                                            if let Some(full_url) = p.image_url(&site, &b) {
                                                let clean_ext = p.ext.clone().unwrap_or_default();
                                                let fname = format!("{}{}", p.tim.unwrap_or(p.no), clean_ext);
                                                let _ = client.download_and_save_original(&b, t_no, &full_url, &fname, &dir).await;
                                            }
                                            tokio::time::sleep(tokio::time::Duration::from_millis(400)).await;
                                        }
                                    }
                                });
                            }
                        },
                        "📥 Archive Media"
                    }
                }
            }

            // In-page search filter
            div {
                class: "thread-search-bar",
                span { class: "search-icon", "🔍" }
                input {
                    class: "thread-search-input",
                    placeholder: "Search posts, comments, authors, or #numbers...",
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

            // Main Content Area based on ViewMode
            if !all_posts.is_empty() {
                {
                    let curr_focused_idx = *focused_post_idx.read();
                    match *view_mode.read() {
                        ThreadViewMode::Gallery => rsx! {
                            GalleryView {
                                thread_no: thread_no,
                                images: gallery_images.clone(),
                                board_code: board_code.clone(),
                                site: site_config.clone(),
                                storage_dir: settings.read().storage_directory.clone(),
                                on_select: move |idx| expanded_image_idx.set(Some(idx)),
                            }
                        },
                        _ => rsx! {
                            div {
                                class: "thread-posts-stream",
                                for (idx, post) in filtered_posts.iter().enumerate() {
                                    SinglePostCard {
                                        key: "{post.no}-{idx}",
                                        tab_id: tab_id,
                                        thread_no: thread_no,
                                        post: post.clone(),
                                        board_code: board_code.clone(),
                                        site: site_config.clone(),
                                        storage_dir: settings.read().storage_directory.clone(),
                                        is_focused: idx == curr_focused_idx,
                                        backlinks: backlinks.read().get(&post.no).cloned().unwrap_or_default(),
                                        on_focus: {
                                            let total = filtered_posts.len();
                                            move |_| {
                                                *focused_post_idx.write() = idx;
                                                if total > 0 && idx + 1 >= total {
                                                    *new_posts_badge.write() = 0;
                                                    if let Some(node) = tree.write().nodes.get_mut(&tab_id) {
                                                        node.unread_count = 0;
                                                    }
                                                }
                                            }
                                        },
                                        on_expand_image: {
                                            let post_no = post.no;
                                            let gal = gallery_images.clone();
                                            let b = board_code.clone();
                                            let t_no = thread_no;
                                            let dir = settings.read().storage_directory.clone();
                                            let site = site_config.clone();
                                            let p = post.clone();
                                            move |_| {
                                                if p.has_file() {
                                                    let b = b.clone();
                                                    let dir = dir.clone();
                                                    let site = site.clone();
                                                    let p = p.clone();
                                                    tokio::spawn(async move {
                                                        let client = ChanClient::new(ChanSite::four_chan());
                                                        if let Some(t_url) = p.thumbnail_url(&site, &b) {
                                                            let fname = format!("{}s.jpg", p.tim.unwrap_or(p.no));
                                                            let _ = client.download_and_save_thumbnail(&b, t_no, &t_url, &fname, &dir).await;
                                                        }
                                                        if let Some(full_url) = p.image_url(&site, &b) {
                                                            let clean_ext = p.ext.clone().unwrap_or_default();
                                                            let fname = format!("{}{}", p.tim.unwrap_or(p.no), clean_ext);
                                                            let _ = client.download_and_save_original(&b, t_no, &full_url, &fname, &dir).await;
                                                        }
                                                    });
                                                }
                                                if let Some(pos) = gal.iter().position(|p| p.no == post_no) {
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
            } else {
                match &*thread_data.read() {
                    Some(Err(err)) => rsx! {
                        div {
                            class: "board-error-card",
                            h3 { "Unable to load thread #{thread_no}" }
                            p { "{err}" }
                            button {
                                class: "btn btn-primary btn-sm",
                                onclick: move |_| {
                                    trigger_incremental_refresh(refresh_ctx);
                                },
                                "Retry"
                            }
                        }
                    },
                    _ => rsx! {
                        div {
                            class: "board-loading-state",
                            div { class: "loading-spinner" }
                            p { "Loading thread #{thread_no} on /{board_code}/..." }
                        }
                    }
                }
            }

            // Lightbox Modal for Gallery and Post Images
            if let Some(idx) = *expanded_image_idx.read() {
                if idx < gallery_images.len() {
                    {
                        let active_img = &gallery_images[idx];
                        let full_url = active_img
                            .local_or_remote_image_url(&site_config, &board_code, thread_no, &settings.read().storage_directory)
                            .unwrap_or_default();
                        let fname = active_img.filename.clone().unwrap_or_else(|| "image".to_string());
                        let ext = active_img.ext.clone().unwrap_or_default();
                        let fullname = format!("{}{}", fname, ext);
                        let dim = format!("{}x{}", active_img.w.unwrap_or(0), active_img.h.unwrap_or(0));
                        let size_str = format_filesize(active_img.fsize.unwrap_or(0));

                        rsx! {
                            div {
                                class: "lightbox-backdrop",
                                onclick: move |_| expanded_image_idx.set(None),
                                div {
                                    class: "lightbox-content",
                                    onclick: move |e| e.stop_propagation(),
                                    div {
                                        class: "lightbox-header",
                                        span { class: "lightbox-title", "{fullname} ({dim}, {size_str}) — Image {idx + 1} of {total_gallery}" }
                                        div {
                                            class: "lightbox-nav-controls",
                                            button {
                                                class: "btn btn-secondary btn-sm",
                                                title: "Previous image (h / Left)",
                                                disabled: idx == 0,
                                                onclick: move |_| {
                                                    if idx > 0 { expanded_image_idx.set(Some(idx - 1)); }
                                                },
                                                "◀ Prev"
                                            }
                                            button {
                                                class: "btn btn-secondary btn-sm",
                                                title: "Next image (l / Right)",
                                                disabled: idx + 1 >= total_gallery,
                                                onclick: move |_| {
                                                    if idx + 1 < total_gallery { expanded_image_idx.set(Some(idx + 1)); }
                                                },
                                                "Next ▶"
                                            }
                                            button {
                                                class: "btn-close",
                                                title: "Close lightbox (Esc)",
                                                onclick: move |_| expanded_image_idx.set(None),
                                                "×"
                                            }
                                        }
                                    }
                                    div {
                                        class: "lightbox-body",
                                        {
                                            let lb_client = ChanClient::new(ChanSite::four_chan());
                                            let lb_b = board_code.clone();
                                            let lb_t = thread_no;
                                            let lb_dir = settings.read().storage_directory.clone();
                                            let lb_url = active_img.image_url(&site_config, &board_code).unwrap_or_default();
                                            let lb_fname = format!("{}{}", active_img.tim.unwrap_or(active_img.no), ext);
                                            tokio::spawn(async move {
                                                if !lb_url.is_empty() {
                                                    let _ = lb_client.download_and_save_original(&lb_b, lb_t, &lb_url, &lb_fname, &lb_dir).await;
                                                }
                                            });
                                        }
                                        if active_img.is_video() {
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
                    let matching_for_bar = matching_post_indices.clone();
                    let posts_for_bar = filtered_posts.clone();
                    let matching_for_bar_prev = matching_post_indices.clone();
                    let posts_for_bar_prev = filtered_posts.clone();
                    rsx! {
                        BottomSearchBar {
                            query: search_query,
                            match_count: matching_post_indices.len(),
                            current_match_idx: current_match_idx,
                            on_next: move |_| jump_to_next_match(&matching_for_bar, active_match_idx, focused_post_idx, &posts_for_bar),
                            on_prev: move |_| jump_to_prev_match(&matching_for_bar_prev, active_match_idx, focused_post_idx, &posts_for_bar_prev),
                            on_close: move |_| is_search_open.set(false),
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn SinglePostCard(
    tab_id: TabId,
    thread_no: u64,
    post: Post,
    board_code: String,
    site: ChanSite,
    storage_dir: std::path::PathBuf,
    is_focused: bool,
    backlinks: Vec<u64>,
    on_focus: EventHandler<()>,
    on_expand_image: EventHandler<()>,
) -> Element {
    let post_no = post.no;
    let card_class = format!(
        "post-card {} {} {}",
        if post.is_op() { "is-op" } else { "is-reply" },
        if is_focused { "is-focused" } else { "" },
        if post.is_deleted() { "is-deleted-post" } else { "" },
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

            // Post Header
            div {
                class: "post-header",
                span { class: "post-no-badge", "#{post.no}" }
                if post.is_op() {
                    span { class: "badge badge-primary", "OP" }
                }
                if post.is_sticky() {
                    span { class: "badge badge-warning", "📌 Sticky" }
                }
                if post.is_closed() {
                    span { class: "badge badge-danger", "🔒 Closed" }
                }
                if post.is_deleted() {
                    span { class: "badge badge-danger post-deleted-badge", "🗑 Deleted" }
                }
                if let Some(flag_src) = post.local_flag_url(&storage_dir) {
                    img {
                        class: "country-flag-icon",
                        src: "{flag_src}",
                        title: post.country_name.as_deref().unwrap_or(""),
                        alt: "flag",
                        loading: "eager",
                    }
                }
                span { class: "post-author", "{post.clean_name()}" }
                if let Some(trip) = &post.trip {
                    span { class: "post-tripcode", "{trip}" }
                }
                if let Some(poster_id) = &post.id {
                    span { class: "post-user-id", "ID: {poster_id}" }
                }
                if let Some(cap) = &post.capcode {
                    span { class: "badge badge-danger", "## {cap}" }
                }
                if let Some(now) = &post.now {
                    span { class: "post-date-time", "{now}" }
                }
            }

            // Subject Line
            if let Some(sub) = post.clean_sub() {
                h3 { class: "post-subject-line", "{sub}" }
            }

            // Post Main Content: Image + Comment
            div {
                class: "post-content-layout",
                if post.has_file() {
                    {
                        let thumb_url = post.local_or_remote_thumbnail_url(&site, &board_code, thread_no, &storage_dir);
                        let full_url = post.local_or_remote_image_url(&site, &board_code, thread_no, &storage_dir);
                        let fname = post.clean_filename().unwrap_or_else(|| "file".to_string());
                        let ext = post.ext.clone().unwrap_or_default();
                        let fullname = format!("{}{}", fname, ext);
                        let dim = format!("{}x{}", post.w.unwrap_or(0), post.h.unwrap_or(0));
                        let size_str = format_filesize(post.fsize.unwrap_or(0));
                        let enc_url = URL_SAFE_NO_PAD.encode(full_url.clone().unwrap_or_default().strip_prefix("archive://file").unwrap_or_default().as_bytes());

                        rsx! {
                            div {
                                class: "post-file-box",
                                div {
                                    class: "file-meta-line",
                                    style: "cursor: pointer;",
                                    onclick: {
                                        let p_no = post_no;
                                        let b = board_code.clone();
                                        let actual_thread_no = thread_no;
                                        let dir = storage_dir.clone();
                                        let site = site.clone();
                                        let p = post.clone();
                                        move |e| {
                                            e.stop_propagation();
                                            if p.has_file() {
                                                let b = b.clone();
                                                let dir = dir.clone();
                                                let site = site.clone();
                                                let p = p.clone();
                                                tokio::spawn(async move {
                                                    let client = ChanClient::new(ChanSite::four_chan());
                                                    if let Some(full_url) = p.image_url(&site, &b) {
                                                        let clean_ext = p.ext.clone().unwrap_or_default();
                                                        let fname = format!("{}{}", p.tim.unwrap_or(p.no), clean_ext);
                                                        let _ = client.download_and_save_original(&b, actual_thread_no, &full_url, &fname, &dir).await;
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
                                        let b = board_code.clone();
                                        let actual_thread_no = thread_no;
                                        let dir = storage_dir.clone();
                                        let site = site.clone();
                                        let p = post.clone();
                                        move |e| {
                                            e.stop_propagation();
                                            if p.has_file() {
                                                let b = b.clone();
                                                let dir = dir.clone();
                                                let site = site.clone();
                                                let p = p.clone();
                                                tokio::spawn(async move {
                                                    let client = ChanClient::new(ChanSite::four_chan());
                                                    if let Some(t_url) = p.thumbnail_url(&site, &b) {
                                                        let fname = format!("{}s.jpg", p.tim.unwrap_or(p.no));
                                                        let _ = client.download_and_save_thumbnail(&b, actual_thread_no, &t_url, &fname, &dir).await;
                                                    }
                                                    if let Some(full_url) = p.image_url(&site, &b) {
                                                        let clean_ext = p.ext.clone().unwrap_or_default();
                                                        let fname = format!("{}{}", p.tim.unwrap_or(p.no), clean_ext);
                                                        let _ = client.download_and_save_original(&b, actual_thread_no, &full_url, &fname, &dir).await;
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
                                            "data-is-video": if post.is_video() { "true" } else { "false" },
                                            "data-enc-src": "media://{enc_url}",
                                            alt: "{fullname}",
                                            loading: "eager",
                                        }
                                    }
                                    if post.is_video() {
                                        span {
                                            class: "video-tag-overlay",
                                            if post.ext.as_deref().map(|e| e.eq_ignore_ascii_case(".mp4")).unwrap_or(false) {
                                                "▶ MP4"
                                            } else {
                                                "▶ WEBM"
                                            }
                                        }
                                    }
                                    if post.is_spoiler() {
                                        span { class: "spoiler-tag-overlay", "SPOILER" }
                                    }
                                }
                            }
                        }
                    }
                }

                // Comment Text with Greentext Formatting
                div {
                    class: "post-comment-body",
                    FormattedComment { comment: post.com.clone().unwrap_or_default() }
                }
            }

            // Reply Backlinks (Replies: >>100000001 >>100000002)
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

/// Gallery Grid Mode (FEATURES.md 5.4)
#[component]
fn GalleryView(
    thread_no: u64,
    images: Vec<Post>,
    board_code: String,
    site: ChanSite,
    storage_dir: std::path::PathBuf,
    on_select: EventHandler<usize>,
) -> Element {
    if images.is_empty() {
        return rsx! {
            div {
                class: "board-empty-results",
                p { "No images found in this thread." }
            }
        };
    }

    rsx! {
        div {
            class: "gallery-grid",
            for (idx, post) in images.iter().enumerate() {
                {
                    let thumb_url = post.local_or_remote_thumbnail_url(&site, &board_code, thread_no, &storage_dir);
                    let fname = post.filename.clone().unwrap_or_else(|| "image".to_string());
                    let ext = post.ext.clone().unwrap_or_default();
                    let fullname = format!("{}{}", fname, ext);
                    let dim = format!("{}x{}", post.w.unwrap_or(0), post.h.unwrap_or(0));
                    let size_str = format_filesize(post.fsize.unwrap_or(0));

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
                                if post.is_spoiler() {
                                    span { class: "spoiler-tag-overlay", "SPOILER" }
                                }
                            }
                            div {
                                class: "gallery-meta",
                                span { class: "gallery-filename", "{fullname}" }
                                span { class: "gallery-dimensions", "{dim} • {size_str}" }
                                span { class: "gallery-post-no", "Post #{post.no}" }
                            }
                        }
                    }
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

fn jump_to_match_idx(
    matching: &[usize],
    target_m_idx: usize,
    mut active_match_idx: Signal<Option<usize>>,
    mut focused_idx: Signal<usize>,
    posts: &[Post],
) {
    if matching.is_empty() || posts.is_empty() || target_m_idx >= matching.len() {
        return;
    }
    active_match_idx.set(Some(target_m_idx));
    let target_post_idx = matching[target_m_idx];
    if let Ok(mut w) = focused_idx.try_write() {
        *w = target_post_idx;
    }
    if let Some(post) = posts.get(target_post_idx) {
        focus_and_scroll_post(post.no);
    }
}

fn jump_to_next_match(
    matching: &[usize],
    active_match_idx: Signal<Option<usize>>,
    focused_idx: Signal<usize>,
    posts: &[Post],
) {
    if matching.is_empty() || posts.is_empty() {
        return;
    }
    let next_m_idx = match *active_match_idx.peek() {
        Some(curr_m) => (curr_m + 1) % matching.len(),
        None => 0,
    };
    jump_to_match_idx(matching, next_m_idx, active_match_idx, focused_idx, posts);
}

fn jump_to_prev_match(
    matching: &[usize],
    active_match_idx: Signal<Option<usize>>,
    focused_idx: Signal<usize>,
    posts: &[Post],
) {
    if matching.is_empty() || posts.is_empty() {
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
    jump_to_match_idx(matching, prev_m_idx, active_match_idx, focused_idx, posts);
}
