use dioxus::prelude::*;
use crate::model::api::client::ChanClient;
use crate::model::api::endpoint::ChanSite;
use crate::model::api::post::{Post, Thread};
use crate::model::settings::AppSettings;
use crate::model::tab::{TabId, TabKind, TabTree};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadViewMode {
    All,
    ImagesOnly,
    Gallery,
}

#[component]
pub fn ThreadView(
    board_code: String,
    thread_no: u64,
    merged_thread_nos: Vec<u64>,
    site: String,
    mut tree: Signal<TabTree>,
    tab_id: TabId,
    settings: Signal<AppSettings>,
) -> Element {
    let mut view_mode = use_signal(|| ThreadViewMode::All);
    let mut search_filter = use_signal(String::new);
    let mut expanded_image_idx = use_signal(|| None::<usize>); // index in gallery/images list
    let mut focused_post_idx = use_signal(|| 0usize);
    let mut show_merge_input = use_signal(|| false);
    let mut merge_input_val = use_signal(String::new);
    let mut refresh_counter = use_signal(|| 0u32);

    let site_config = ChanSite::four_chan();
    let client = ChanClient::new(site_config.clone());

    // Asynchronous resource to load primary thread and any merged threads
    let board_clone = board_code.clone();
    let storage_dir = settings.read().storage_directory.clone();
    let merged_list = merged_thread_nos.clone();
    let _refresh = *refresh_counter.read();

    let thread_resource = use_resource(move || {
        let client = client.clone();
        let b = board_clone.clone();
        let dir = storage_dir.clone();
        let merged = merged_list.clone();

        async move {
            // 1. Fetch primary thread
            let mut main_thread = client.fetch_thread(&b, thread_no, Some(&dir)).await?;

            // 2. Fetch and merge additional threads (FEATURES.md 5.2)
            for &extra_no in &merged {
                if let Ok(extra_thread) = client.fetch_thread(&b, extra_no, Some(&dir)).await {
                    main_thread.posts.extend(extra_thread.posts);
                }
            }

            // Deduplicate and sort chronologically
            main_thread.posts.sort_by_key(|p| p.time);
            main_thread.posts.dedup_by_key(|p| p.no);

            Ok::<Thread, crate::model::api::ApiError>(main_thread)
        }
    });

    let thread_data = thread_resource.read();

    // Collect all posts and compute quote backlinks map
    let all_posts: Vec<Post> = match &*thread_data {
        Some(Ok(thread)) => thread.posts.clone(),
        _ => Vec::new(),
    };

    // Pre-calculate reply backlinks: post_no -> list of replying post numbers
    let mut backlinks: HashMap<u64, Vec<u64>> = HashMap::new();
    for post in &all_posts {
        for quoted_no in post.extract_reply_quotes() {
            backlinks.entry(quoted_no).or_default().push(post.no);
        }
    }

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

    // Handlers
    let handle_add_merge_thread = {
        let b_code = board_code.clone();
        let s_str = site.clone();
        let mut merged_list = merged_thread_nos.clone();
        move |extra_no: u64| {
            if extra_no != thread_no && !merged_list.contains(&extra_no) {
                merged_list.push(extra_no);
                let title = format!("/{}/ - #{} (+{} merged)", b_code, thread_no, merged_list.len());
                let mut t = tree.write();
                t.rename_tab(tab_id, title.clone());
                if let Some(node) = t.get_node_mut(tab_id) {
                    node.kind = TabKind::Thread {
                        board_code: b_code.clone(),
                        thread_no,
                        merged_thread_nos: merged_list.clone(),
                        title,
                        site: s_str.clone(),
                    };
                }
            }
            show_merge_input.set(false);
            merge_input_val.set(String::new());
        }
    };

    let handle_remove_merge_thread = {
        let b_code = board_code.clone();
        let s_str = site.clone();
        let mut merged_list = merged_thread_nos.clone();
        move |remove_no: u64| {
            merged_list.retain(|&no| no != remove_no);
            let title = if merged_list.is_empty() {
                format!("/{}/ - #{}", b_code, thread_no)
            } else {
                format!("/{}/ - #{} (+{} merged)", b_code, thread_no, merged_list.len())
            };
            let mut t = tree.write();
            t.rename_tab(tab_id, title.clone());
            if let Some(node) = t.get_node_mut(tab_id) {
                node.kind = TabKind::Thread {
                    board_code: b_code.clone(),
                    thread_no,
                    merged_thread_nos: merged_list.clone(),
                    title,
                    site: s_str.clone(),
                };
            }
        }
    };

    // Vim-style keyboard shortcuts (RULES.md 4.1)
    let total_filtered = filtered_posts.len();
    let total_gallery = gallery_images.len();
    let keydown_filtered = filtered_posts.clone();
    let keydown_gallery = gallery_images.clone();

    // Automatically scroll focused post into view when navigating
    let scroll_posts = filtered_posts.clone();
    use_effect(move || {
        let idx = *focused_post_idx.read();
        if idx < scroll_posts.len() {
            scroll_post_into_view(scroll_posts[idx].no);
        }
    });

    let handle_keydown = move |evt: KeyboardEvent| {
        let key = evt.key();
        match key {
            // j / ArrowDown: Next post (scrolled into view)
            Key::Character(ref c) if c == "j" => {
                let curr = *focused_post_idx.read();
                if curr + 1 < total_filtered {
                    let next = curr + 1;
                    focused_post_idx.set(next);
                    scroll_post_into_view(keydown_filtered[next].no);
                }
            }
            Key::ArrowDown => {
                let curr = *focused_post_idx.read();
                if curr + 1 < total_filtered {
                    let next = curr + 1;
                    focused_post_idx.set(next);
                    scroll_post_into_view(keydown_filtered[next].no);
                }
            }
            // k / ArrowUp: Previous post (scrolled into view)
            Key::Character(ref c) if c == "k" => {
                let curr = *focused_post_idx.read();
                if curr > 0 {
                    let prev = curr - 1;
                    focused_post_idx.set(prev);
                    scroll_post_into_view(keydown_filtered[prev].no);
                }
            }
            Key::ArrowUp => {
                let curr = *focused_post_idx.read();
                if curr > 0 {
                    let prev = curr - 1;
                    focused_post_idx.set(prev);
                    scroll_post_into_view(keydown_filtered[prev].no);
                }
            }
            // g: Jump to top (OP post)
            Key::Character(ref c) if c == "g" => {
                if !keydown_filtered.is_empty() {
                    focused_post_idx.set(0);
                    scroll_post_into_view(keydown_filtered[0].no);
                }
            }
            // G: Jump to bottom (latest reply)
            Key::Character(ref c) if c == "G" => {
                if total_filtered > 0 {
                    let last = total_filtered - 1;
                    focused_post_idx.set(last);
                    scroll_post_into_view(keydown_filtered[last].no);
                }
            }
            // i: Toggle Images Only mode
            Key::Character(ref c) if c.eq_ignore_ascii_case("i") => {
                let next = match *view_mode.read() {
                    ThreadViewMode::ImagesOnly => ThreadViewMode::All,
                    _ => ThreadViewMode::ImagesOnly,
                };
                view_mode.set(next);
            }
            // v: Toggle Gallery mode
            Key::Character(ref c) if c.eq_ignore_ascii_case("v") => {
                let next = match *view_mode.read() {
                    ThreadViewMode::Gallery => ThreadViewMode::All,
                    _ => ThreadViewMode::Gallery,
                };
                view_mode.set(next);
            }
            // m: Toggle merge input bar
            Key::Character(ref c) if c.eq_ignore_ascii_case("m") => {
                let cur = *show_merge_input.read();
                show_merge_input.set(!cur);
            }
            // r: Refresh thread
            Key::Character(ref c) if c.eq_ignore_ascii_case("r") => {
                let r = *refresh_counter.read();
                refresh_counter.set(r + 1);
            }
            // x / e: Open expanded lightbox on focused post
            Key::Character(ref c) if c.eq_ignore_ascii_case("x") || c.eq_ignore_ascii_case("e") => {
                let curr = *focused_post_idx.read();
                if curr < keydown_filtered.len() && keydown_filtered[curr].has_file() {
                    let post_no = keydown_filtered[curr].no;
                    if let Some(pos) = keydown_gallery.iter().position(|p| p.no == post_no) {
                        expanded_image_idx.set(Some(pos));
                    }
                }
            }
            // Escape: Close lightbox, cancel merge input, or return to normal mode
            Key::Escape => {
                if expanded_image_idx.read().is_some() {
                    expanded_image_idx.set(None);
                } else if *show_merge_input.read() {
                    show_merge_input.set(false);
                } else if *view_mode.read() != ThreadViewMode::All {
                    view_mode.set(ThreadViewMode::All);
                }
            }
            _ => {}
        }
    };

    let title_board = board_code.clone();

    rsx! {
        div {
            class: "thread-view-container",
            tabindex: "0",
            onkeydown: handle_keydown,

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

                // Actions: Merge Threads (FEATURES.md 5.2) & Refresh
                div {
                    class: "toolbar-right",
                    button {
                        class: format!("btn btn-sm {}", if *show_merge_input.read() { "btn-primary" } else { "btn-secondary" }),
                        title: "Merge another thread into this view (m)",
                        onclick: move |_| {
                            let cur = *show_merge_input.read();
                            show_merge_input.set(!cur);
                        },
                        "🔗 Merge Thread (m)"
                    }
                    button {
                        class: "btn btn-secondary btn-sm",
                        title: "Refresh thread (r)",
                        onclick: move |_| {
                            let r = *refresh_counter.read();
                            refresh_counter.set(r + 1);
                        },
                        "🔄 Refresh"
                    }
                }
            }

            // Merged Threads Banner & Controller (FEATURES.md 5.2)
            if !merged_thread_nos.is_empty() || *show_merge_input.read() {
                div {
                    class: "merged-threads-bar",
                    span { class: "merged-label", "Merged Threads:" }
                    span { class: "merged-pill base-thread", "#{thread_no} (Primary)" }
                    for &m_no in &merged_thread_nos {
                        span {
                            class: "merged-pill",
                            "#{m_no}"
                            button {
                                class: "merged-remove-btn",
                                title: "Unmerge thread #{m_no}",
                                onclick: {
                                    let mut handler = handle_remove_merge_thread.clone();
                                    move |_| handler(m_no)
                                },
                                "×"
                            }
                        }
                    }

                    if *show_merge_input.read() {
                        div {
                            class: "merge-input-group",
                            input {
                                class: "form-control merge-input",
                                placeholder: "Enter thread # to merge...",
                                value: "{merge_input_val}",
                                autofocus: true,
                                oninput: move |e| merge_input_val.set(e.value()),
                                onkeydown: {
                                    let mut handler = handle_add_merge_thread.clone();
                                    move |e: KeyboardEvent| {
                                        if e.key() == Key::Enter {
                                            if let Ok(num) = merge_input_val.read().trim().parse::<u64>() {
                                                handler(num);
                                            }
                                        } else if e.key() == Key::Escape {
                                            show_merge_input.set(false);
                                        }
                                    }
                                },
                            }
                            button {
                                class: "btn btn-primary btn-sm",
                                onclick: {
                                    let mut handler = handle_add_merge_thread.clone();
                                    move |_| {
                                        if let Ok(num) = merge_input_val.read().trim().parse::<u64>() {
                                            handler(num);
                                        }
                                    }
                                },
                                "Add"
                            }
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
            match &*thread_data {
                Some(Ok(_)) => {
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
                                        post: post.clone(),
                                        board_code: board_code.clone(),
                                        site: site_config.clone(),
                                        is_focused: *focused_post_idx.read() == idx,
                                        backlinks: backlinks.get(&post.no).cloned().unwrap_or_default(),
                                        on_focus: move |_| focused_post_idx.set(idx),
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
                }
                Some(Err(err)) => rsx! {
                    div {
                        class: "board-error-card",
                        h3 { "Unable to load thread #{thread_no}" }
                        p { "{err}" }
                        button {
                            class: "btn btn-primary btn-sm",
                            onclick: move |_| {
                                let r = *refresh_counter.read();
                                refresh_counter.set(r + 1);
                            },
                            "Retry"
                        }
                    }
                },
                None => rsx! {
                    div {
                        class: "board-loading-state",
                        div { class: "loading-spinner" }
                        p { "Loading thread #{thread_no} on /{board_code}/..." }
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

#[component]
fn SinglePostCard(
    post: Post,
    board_code: String,
    site: ChanSite,
    is_focused: bool,
    backlinks: Vec<u64>,
    on_focus: EventHandler<()>,
    on_expand_image: EventHandler<()>,
) -> Element {
    let card_class = format!(
        "post-card {} {}",
        if post.is_op() { "is-op" } else { "is-reply" },
        if is_focused { "is-focused" } else { "" }
    );

    rsx! {
        article {
            class: "{card_class}",
            id: "post-{post.no}",
            onclick: move |_| {
                on_focus.call(());
                scroll_post_into_view(post.no);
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
                                    onclick: move |e| {
                                        e.stop_propagation();
                                        on_expand_image.call(());
                                    },
                                    if let Some(src) = thumb_url {
                                        img {
                                            class: "file-thumbnail",
                                            src: "{src}",
                                            alt: "{fullname}",
                                            loading: "lazy",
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

fn scroll_post_into_view(post_no: u64) {
    let script = format!(
        "let el = document.getElementById('post-{}'); if (el) el.scrollIntoView({{ behavior: 'smooth', block: 'nearest' }});",
        post_no
    );
    let _ = document::eval(&script);
}

fn highlight_post(post_no: u64) {
    let script = format!(
        "let el = document.getElementById('post-{}'); if (el) {{ el.classList.add('is-highlighted'); setTimeout(() => el.classList.remove('is-highlighted'), 1800); }}",
        post_no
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
