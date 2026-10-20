use dioxus::prelude::*;
use crate::model::api::client::ChanClient;
use crate::model::api::endpoint::ChanSite;
use crate::model::api::post::Post;
use crate::model::command::{AppCommand, CommandEvent};
use crate::model::settings::AppSettings;
use crate::model::tab::{TabId, TabKind, TabTree};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadViewMode {
    All,
    ImagesOnly,
    Gallery,
}

fn trigger_incremental_refresh(
    mut is_refreshing: Signal<bool>,
    current_board: Signal<String>,
    current_thread_no: Signal<u64>,
    settings: Signal<AppSettings>,
    mut incremental_posts: Signal<Vec<Post>>,
    mut known_post_ids: Signal<HashSet<u64>>,
    mut new_posts_badge: Signal<usize>,
) {
    if *is_refreshing.read() {
        return;
    }
    *is_refreshing.write() = true;
    let b = current_board.read().clone();
    let t_no = *current_thread_no.read();
    let dir = settings.read().storage_directory.clone();

    spawn(async move {
        let client = ChanClient::new(ChanSite::four_chan());
        if let Ok(updated_thread) = client.fetch_thread(&b, t_no, Some(&dir)).await {
            let mut current_inc = incremental_posts.read().clone();
            let mut added_count = 0;
            for p in updated_thread.posts {
                if !known_post_ids.read().contains(&p.no) {
                    known_post_ids.write().insert(p.no);
                    current_inc.push(p);
                    added_count += 1;
                }
            }

            if added_count > 0 {
                *new_posts_badge.write() = added_count;
                *incremental_posts.write() = current_inc;
            }
        }
        *is_refreshing.write() = false;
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
    let mut expanded_image_idx = use_signal(|| None::<usize>); // index in gallery/images list
    let mut focused_post_idx = use_signal(|| 0usize);
    let is_refreshing = use_signal(|| false);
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

    // Asynchronous resource to load base thread
    let thread_resource = use_resource(move || {
        let client = ChanClient::new(ChanSite::four_chan());
        let b = current_board.read().clone();
        let t_no = *current_thread_no.read();
        let dir = settings.read().storage_directory.clone();

        async move {
            client.fetch_thread(&b, t_no, Some(&dir)).await
        }
    });

    let thread_data = thread_resource.read();

    if let Some(Ok(base_thread)) = &*thread_data
        && known_post_ids.read().is_empty()
    {
        let mut ids = known_post_ids.write();
        for p in &base_thread.posts {
            ids.insert(p.no);
        }
    }

    // Base posts + incrementally appended posts (preserves DOM and scroll position)
    let all_posts: Vec<Post> = match &*thread_data {
        Some(Ok(thread)) => {
            let mut posts = thread.posts.clone();
            posts.extend(incremental_posts.read().clone());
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
            let sub_match = p.sub.as_deref().unwrap_or("").to_lowercase().contains(&query);
            let com_match = p.com.as_deref().unwrap_or("").to_lowercase().contains(&query);
            let name_match = p.name.to_lowercase().contains(&query);
            let no_match = p.no.to_string().contains(&query);
            sub_match || com_match || name_match || no_match
        })
        .cloned()
        .collect();

    // Collect all images for Gallery Mode (FEATURES.md 5.4)
    let gallery_images: Vec<Post> = all_posts.iter().filter(|p| p.has_file()).cloned().collect();
    let total_gallery = gallery_images.len();

    let command_bus = try_use_context::<Signal<Option<CommandEvent>>>();
    let mut last_cmd_id = use_signal(|| 0u64);

    // React to commands dispatched from the application root specifically for this active tab
    use_effect(move || {
        if let Some(bus) = command_bus
            && let Some(event) = *bus.read()
            && event.id != *last_cmd_id.peek()
            && (event.target_tab_id == Some(tab_id) || event.target_tab_id.is_none())
        {
            *last_cmd_id.write() = event.id;
            match event.command {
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
                    trigger_incremental_refresh(
                        is_refreshing,
                        current_board,
                        current_thread_no,
                        settings,
                        incremental_posts,
                        known_post_ids,
                        new_posts_badge,
                    );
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
                    if expanded_image_idx.read().is_some() {
                        expanded_image_idx.set(None);
                    } else if *view_mode.read() != ThreadViewMode::All {
                        view_mode.set(ThreadViewMode::All);
                    }
                }
                _ => {}
            }
        }
    });

    let title_board = board_code.clone();

    rsx! {
        div {
            class: "thread-view-container",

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
                            trigger_incremental_refresh(
                                is_refreshing,
                                current_board,
                                current_thread_no,
                                settings,
                                incremental_posts,
                                known_post_ids,
                                new_posts_badge,
                            );
                        },
                        if *is_refreshing.read() {
                            "🔄 Fetching..."
                        } else {
                            "🔄 Refresh (r)"
                        }
                    }
                    if *new_posts_badge.read() > 0 {
                        span {
                            class: "badge badge-success",
                            "+{*new_posts_badge.read()} new"
                        }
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
                match *view_mode.read() {
                    ThreadViewMode::Gallery => rsx! {
                        GalleryView {
                            images: gallery_images.clone(),
                            board_code: board_code.clone(),
                            site: site_config.clone(),
                            on_select: move |idx| expanded_image_idx.set(Some(idx)),
                        }
                    },
                    _ => rsx! {
                        div {
                            class: "thread-posts-stream",
                            for (idx, post) in filtered_posts.iter().enumerate() {
                                SinglePostCard {
                                    key: "{post.no}",
                                    tab_id: tab_id,
                                    post: post.clone(),
                                    board_code: board_code.clone(),
                                    site: site_config.clone(),
                                    is_initial_active: idx == 0,
                                    backlinks: backlinks.read().get(&post.no).cloned().unwrap_or_default(),
                                    on_focus: move |_| { *focused_post_idx.write() = idx; },
                                    on_expand_image: {
                                        let post_no = post.no;
                                        let gal = gallery_images.clone();
                                        move |_| {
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
            } else {
                match &*thread_data {
                    Some(Err(err)) => rsx! {
                        div {
                            class: "board-error-card",
                            h3 { "Unable to load thread #{thread_no}" }
                            p { "{err}" }
                            button {
                                class: "btn btn-primary btn-sm",
                                onclick: move |_| {
                                    trigger_incremental_refresh(
                                        is_refreshing,
                                        current_board,
                                        current_thread_no,
                                        settings,
                                        incremental_posts,
                                        known_post_ids,
                                        new_posts_badge,
                                    );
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
                        let full_url = active_img.image_url(&site_config, &board_code).unwrap_or_default();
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
                                        if active_img.is_video() {
                                            video {
                                                src: "{full_url}",
                                                class: "lightbox-video",
                                                controls: true,
                                                autoplay: true,
                                                loop: true,
                                                playsinline: true,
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
        }
    }
}

#[component]
fn SinglePostCard(
    tab_id: TabId,
    post: Post,
    board_code: String,
    site: ChanSite,
    is_initial_active: bool,
    backlinks: Vec<u64>,
    on_focus: EventHandler<()>,
    on_expand_image: EventHandler<()>,
) -> Element {
    let post_no = post.no;
    let card_class = format!(
        "post-card {} {}",
        if post.is_op() { "is-op" } else { "is-reply" },
        if is_initial_active { "is-focused" } else { "" }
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
                if let Some(flag_src) = post.flag_url(&site) {
                    img {
                        class: "country-flag-icon",
                        src: "{flag_src}",
                        title: post.country_name.as_deref().unwrap_or(""),
                        alt: "flag",
                    }
                }
                span { class: "post-author", "{post.name}" }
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
            if let Some(sub) = &post.sub {
                h3 { class: "post-subject-line", "{sub}" }
            }

            // Post Main Content: Image + Comment
            div {
                class: "post-content-layout",
                if post.has_file() {
                    {
                        let thumb_url = post.thumbnail_url(&site, &board_code);
                        let full_url = post.image_url(&site, &board_code);
                        let fname = post.filename.clone().unwrap_or_else(|| "file".to_string());
                        let ext = post.ext.clone().unwrap_or_default();
                        let fullname = format!("{}{}", fname, ext);
                        let dim = format!("{}x{}", post.w.unwrap_or(0), post.h.unwrap_or(0));
                        let size_str = format_filesize(post.fsize.unwrap_or(0));

                        rsx! {
                            div {
                                class: "post-file-box",
                                div {
                                    class: "file-meta-line",
                                    span { class: "file-name-label", title: "{fullname}", "{fullname}" }
                                    span { class: "file-dimensions", "({dim}, {size_str})" }
                                }
                                div {
                                    class: "file-thumb-container",
                                    id: "{thumb_id}",
                                    onclick: {
                                        let p_no = post_no;
                                        move |e| {
                                            e.stop_propagation();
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
                                            alt: "{fullname}",
                                            loading: "lazy",
                                        }
                                    }
                                    if post.is_video() {
                                        span { class: "video-tag-overlay", "▶ WEBM" }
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
    images: Vec<Post>,
    board_code: String,
    site: ChanSite,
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
                    let thumb_url = post.thumbnail_url(&site, &board_code);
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
                                        loading: "lazy",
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
    let formatted = raw.replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<p>", "")
        .replace("</p>", "\n");

    let mut out = String::with_capacity(formatted.len());
    let mut in_tag = false;

    for ch in formatted.chars() {
        if ch == '<' {
            in_tag = true;
        } else if ch == '>' {
            in_tag = false;
        } else if !in_tag {
            out.push(ch);
        }
    }

    out.replace("&gt;", ">")
        .replace("&lt;", "<")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#039;", "'")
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
