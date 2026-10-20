use dioxus::prelude::*;
use crate::model::api::client::ChanClient;
use crate::model::api::endpoint::ChanSite;
use crate::model::api::index::PageThread;
use crate::model::api::post::Post;
use crate::model::command::{AppCommand, CommandEvent};
use crate::model::settings::AppSettings;
use crate::model::tab::{TabId, TabKind, TabTree};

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
    let mut expanded_image = use_signal(|| None::<(String, String, String)>);
    let mut refresh_counter = use_signal(|| 0u32);
    let mut focused_thread_idx = use_signal(|| 0usize);

    let site_config = ChanSite::four_chan();
    let client = ChanClient::new(site_config.clone());

    // Asynchronous resource to fetch index page (with offline/fixture fallback)
    let board_clone = board_code.clone();
    let storage_dir = settings.read().storage_directory.clone();

    let index_resource = use_resource(move || {
        let client = client.clone();
        let b = board_clone.clone();
        let dir = storage_dir.clone();
        let _ = *refresh_counter.read();
        let current_p = *current_page.read();
        async move {
            client.fetch_index_page(&b, current_p, Some(&dir)).await
        }
    });

    let index_data = index_resource.read();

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
                    let sub_match = op.sub.as_deref().unwrap_or("").to_lowercase().contains(&query);
                    let com_match = op.com.as_deref().unwrap_or("").to_lowercase().contains(&query);
                    let name_match = op.name.to_lowercase().contains(&query);
                    sub_match || com_match || name_match
                } else {
                    false
                }
            })
            .cloned()
            .collect(),
        _ => Vec::new(),
    };

    let threads_for_commands = filtered_threads.clone();

    // Keyboard navigation within board view (Rule 4)
    let mut tree_clone = tree;
    let b_code_key = board_code.clone();
    let site_key = site.clone();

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
            let total = threads_for_commands.len();
            match event.command {
                AppCommand::NavigateNext => {
                    let curr = *focused_thread_idx.peek();
                    if curr + 1 < total {
                        let next = curr + 1;
                        *focused_thread_idx.write() = next;
                        if let Some(op) = threads_for_commands[next].op() {
                            scroll_thread_into_view(tab_id, op.no);
                        }
                    }
                }
                AppCommand::NavigatePrev => {
                    let curr = *focused_thread_idx.peek();
                    if curr > 0 {
                        let prev = curr - 1;
                        *focused_thread_idx.write() = prev;
                        if let Some(op) = threads_for_commands[prev].op() {
                            scroll_thread_into_view(tab_id, op.no);
                        }
                    }
                }
                AppCommand::NavigateTop => {
                    if total > 0 {
                        *focused_thread_idx.write() = 0;
                        if let Some(op) = threads_for_commands[0].op() {
                            scroll_thread_into_view(tab_id, op.no);
                        }
                    }
                }
                AppCommand::NavigateBottom => {
                    if total > 0 {
                        let last = total - 1;
                        *focused_thread_idx.write() = last;
                        if let Some(op) = threads_for_commands[last].op() {
                            scroll_thread_into_view(tab_id, op.no);
                        }
                    }
                }
                AppCommand::OpenSelected => {
                    let curr = *focused_thread_idx.peek();
                    if curr < threads_for_commands.len()
                        && let Some(op) = threads_for_commands[curr].op()
                    {
                        let thread_no = op.no;
                        let subject = op.sub.clone().unwrap_or_default();
                        let title = if subject.trim().is_empty() {
                            format!("/{}/ - #{thread_no}", b_code_key)
                        } else {
                            format!("/{}/ - {}", b_code_key, subject)
                        };
                        tree_clone.write().add_tab(
                            Some(tab_id),
                            title.clone(),
                            TabKind::thread(b_code_key.clone(), thread_no, title, site_key.clone()),
                        );
                    }
                }
                AppCommand::RefreshView => {
                    let current = *refresh_counter.read();
                    refresh_counter.set(current + 1);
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
                    expanded_image.set(None);
                }
                _ => {}
            }
        }
    });

    let title_board_display = board_code.clone();

    rsx! {
        div {
            class: "board-view-container",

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
                        onclick: move |_| {
                            let current = *refresh_counter.read();
                            refresh_counter.set(current + 1);
                        },
                        "🔄 Refresh"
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
                                        key: "{thread.op().map(|o| o.no).unwrap_or(idx as u64)}",
                                        tab_id: tab_id,
                                        thread: thread.clone(),
                                        board_code: board_code.clone(),
                                        site: site_config.clone(),
                                        is_focused: *focused_thread_idx.read() == idx,
                                        on_focus: move |_| focused_thread_idx.set(idx),
                                        on_open: {
                                            let b_code = board_code.clone();
                                            let s_str = site.clone();
                                            move |(thread_no, subject): (u64, String)| {
                                                let title = if subject.trim().is_empty() {
                                                    format!("/{}/ - #{thread_no}", b_code)
                                                } else {
                                                    format!("/{}/ - {}", b_code, subject)
                                                };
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
                            onclick: move |_| {
                                let current = *refresh_counter.read();
                                refresh_counter.set(current + 1);
                            },
                            "Retry"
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
                                    src: "{url}",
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
        }
    }
}

#[component]
fn ThreadCard(
    tab_id: TabId,
    thread: PageThread,
    board_code: String,
    site: ChanSite,
    is_focused: bool,
    on_focus: EventHandler<()>,
    on_open: EventHandler<(u64, String)>,
    mut expanded_image: Signal<Option<(String, String, String)>>,
) -> Element {
    let Some(op) = thread.op() else { return rsx! {}; };
    let op_no = op.no;
    let subject = op.sub.clone().unwrap_or_default();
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
                        let thumb_url = op.thumbnail_url(&site, &board_code);
                        let full_url = op.image_url(&site, &board_code);
                        let fname = op.filename.clone().unwrap_or_else(|| "image".to_string());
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
                                    span { class: "file-name-label", title: "{fullname}", "{fullname}" }
                                    span { class: "file-dimensions", "({meta_desc})" }
                                }
                                div {
                                    class: "file-thumb-container",
                                    id: "{thumb_id}",
                                    onclick: {
                                        let p_no = op_no;
                                        move |e| {
                                            e.stop_propagation();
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
                                            loading: "lazy",
                                        }
                                    }
                                    if op.is_video() {
                                        span { class: "video-tag-overlay", "▶ WEBM" }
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
                        if let Some(flag_src) = op.flag_url(&site) {
                            img {
                                class: "country-flag-icon",
                                src: "{flag_src}",
                                title: op.country_name.as_deref().unwrap_or(""),
                                alt: "flag",
                            }
                        }
                        span { class: "post-author", "{op.name}" }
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
                    if let Some(sub) = &op.sub {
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
                                    let sub = subject.clone();
                                    move |e| {
                                        e.stop_propagation();
                                        on_open.call((op_no, sub.clone()));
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
                        let sub = subject.clone();
                        move |e| {
                            e.stop_propagation();
                            on_open.call((op_no, sub.clone()));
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
                            reply: reply.clone(),
                            board_code: board_code.clone(),
                            site: site.clone(),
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
    reply: Post,
    board_code: String,
    site: ChanSite,
    mut expanded_image: Signal<Option<(String, String, String)>>,
) -> Element {
    rsx! {
        div {
            class: "teaser-reply-card",
            // Header Line
            div {
                class: "reply-header",
                span { class: "reply-no", "#{reply.no}" }
                if let Some(flag_src) = reply.flag_url(&site) {
                    img {
                        class: "country-flag-icon",
                        src: "{flag_src}",
                        alt: "flag",
                    }
                }
                span { class: "reply-author", "{reply.name}" }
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
                        let thumb_url = reply.thumbnail_url(&site, &board_code);
                        let full_url = reply.image_url(&site, &board_code);
                        let fname = reply.filename.clone().unwrap_or_else(|| "thumb".to_string());
                        let ext = reply.ext.clone().unwrap_or_default();
                        let fullname = format!("{}{}", fname, ext);
                        let meta_desc = format!("{}x{}, {}", reply.w.unwrap_or(0), reply.h.unwrap_or(0), format_filesize(reply.fsize.unwrap_or(0)));

                        rsx! {
                            div {
                                class: "reply-file-thumb",
                                onclick: move |e| {
                                    e.stop_propagation();
                                    if let Some(url) = full_url.clone() {
                                        expanded_image.set(Some((url, fullname.clone(), meta_desc.clone())));
                                    }
                                },
                                if let Some(src) = thumb_url {
                                    img {
                                        src: "{src}",
                                        class: "reply-img",
                                        alt: "{fullname}",
                                        loading: "lazy",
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
