//! Toolkit-free asynchronous Tokio tasks (`PluginTask<Message>`) and media clipboard loaders.

use std::sync::Arc;

use bough_core::MediaKey;
use bough_runtime::{
    ClipboardPayload, PluginTask, open_ephemeral_media_player, open_native_media_player,
};

use crate::core::message::{CrossQuoteFetchOutcome, Message};
use crate::model::api::RequestPriority;
use crate::model::api::client::ChanClient;
use crate::model::api::post::{Post, Thread, decode_archive_subpost_key};
use crate::model::archive_store::ArchiveStore;
use crate::model::tab::{ChildThreadInfo, TabId};

pub async fn download_thread_post_original(
    client: ChanClient,
    store: Option<ArchiveStore>,
    board_code: String,
    thread_no: u64,
    op_time: u64,
    post: Post,
) -> (u64, Result<MediaKey, String>) {
    let p_key = post.stream_key();
    let from_ext = post.archive_media_url.is_some()
        || post.archive_thumb_url.is_some()
        || post.archive_media_unavailable;
    match client
        .download_thread_post_original_with_fallback(
            &board_code,
            thread_no,
            op_time,
            &post,
            from_ext,
            store.as_ref(),
        )
        .await
    {
        Ok(key) => (p_key, Ok(key)),
        Err(e) => (p_key, Err(e.to_string())),
    }
}

pub fn load_media_clipboard_payload(
    client: &ChanClient,
    store: Option<&ArchiveStore>,
    key: &MediaKey,
) -> Result<ClipboardPayload, String> {
    if !client.is_valid_media(store, key) {
        return Err("Media file does not exist or is invalid".to_string());
    }

    let is_raster = key
        .extension()
        .map(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "gif" | "webp"
            )
        })
        .unwrap_or(false);

    if is_raster {
        let decoded = match key {
            MediaKey::Ephemeral(_) => client
                .get_private_media(key)
                .and_then(|bytes| image::load_from_memory(&bytes).ok()),
            MediaKey::Disk(path) => image::open(path).ok(),
        };
        if let Some(dyn_img) = decoded {
            let rgba = dyn_img.to_rgba8();
            let width = rgba.width();
            let height = rgba.height();
            return Ok(ClipboardPayload::RgbaImage {
                width,
                height,
                rgba: Arc::new(rgba.into_raw()),
            });
        }
    }

    let Some(disk_path) = key.as_disk_path() else {
        return Err("Cannot copy private non-raster media file path to clipboard".to_string());
    };

    Ok(ClipboardPayload::Files(vec![disk_path.to_path_buf()]))
}

pub async fn download_and_load_clipboard_media_payload(
    client: ChanClient,
    store: Option<ArchiveStore>,
    board_code: String,
    thread_no: u64,
    op_time: u64,
    post: Post,
) -> (u64, Result<MediaKey, String>, Option<ClipboardPayload>) {
    let (post_no, result) = download_thread_post_original(
        client.clone(),
        store.clone(),
        board_code,
        thread_no,
        op_time,
        post,
    )
    .await;
    let clipboard_payload = match &result {
        Ok(key) => {
            let key_cloned = key.clone();
            tokio::task::spawn_blocking(move || {
                load_media_clipboard_payload(&client, store.as_ref(), &key_cloned).ok()
            })
            .await
            .ok()
            .flatten()
        }
        Err(_) => None,
    };
    (post_no, result, clipboard_payload)
}

/// Opens a resolved [`MediaKey`] (`MediaKey::Disk` or `PrivateTab` `MediaKey::Ephemeral`) in the
/// user's native OS media player, staging ephemeral RAM media via [`open_ephemeral_media_player`].
pub fn open_resolved_chan_media_in_player(
    client: &ChanClient,
    key: &MediaKey,
    is_sandboxed: bool,
) -> Result<(), String> {
    match key {
        MediaKey::Disk(disk_path) => {
            open_native_media_player(&disk_path.to_string_lossy(), is_sandboxed)
        }
        MediaKey::Ephemeral(_) => {
            let bytes = client
                .get_private_media(key)
                .ok_or_else(|| "Ephemeral media bytes missing".to_string())?;
            open_ephemeral_media_player(&bytes, key.extension(), is_sandboxed).map(|_| ())
        }
    }
}

pub async fn download_and_open_video(
    client: ChanClient,
    store: Option<ArchiveStore>,
    board_code: String,
    thread_no: u64,
    op_time: u64,
    post: Post,
    is_sandboxed: bool,
) -> (u64, Result<MediaKey, String>) {
    let (post_no, result) = download_thread_post_original(
        client.clone(),
        store,
        board_code,
        thread_no,
        op_time,
        post,
    )
    .await;
    if let Ok(ref key) = result {
        let _ = open_resolved_chan_media_in_player(&client, key, is_sandboxed);
    }
    (post_no, result)
}

pub fn fetch_board(
    client: ChanClient,
    store: Option<ArchiveStore>,
    tab_id: TabId,
    board_code: &str,
    page: u32,
) -> PluginTask<Message> {
    let b = board_code.to_string();
    PluginTask::perform(
        async move {
            let res = client
                .fetch_index_page(&b, page, store.as_ref())
                .await
                .map_err(|e| e.to_string());
            if let (Ok(index), Some(s)) = (&res, store) {
                let b_warm = b.clone();
                let ops: Vec<Post> = index
                    .threads
                    .iter()
                    .filter_map(|t| t.op().cloned())
                    .collect();
                let _ = tokio::task::spawn_blocking(move || {
                    for op in &ops {
                        if op.has_file() {
                            let _ = s.resolve_board_thumbnail(&b_warm, op);
                        }
                    }
                })
                .await;
            }
            res
        },
        move |result| Message::BoardLoaded { tab_id, result },
    )
}

pub fn fetch_catalog(
    client: ChanClient,
    store: Option<ArchiveStore>,
    tab_id: TabId,
    board_code: &str,
) -> PluginTask<Message> {
    let b = board_code.to_string();
    PluginTask::perform(
        async move {
            client
                .fetch_catalog(&b, store.as_ref())
                .await
                .map_err(|e| e.to_string())
        },
        move |result| Message::CatalogLoaded { tab_id, result },
    )
}

pub fn fetch_thread(
    client: ChanClient,
    store: Option<ArchiveStore>,
    tab_id: TabId,
    board_code: &str,
    thread_no: u64,
) -> PluginTask<Message> {
    fetch_thread_with_existing(client, store, None, tab_id, board_code, thread_no)
}

pub fn fetch_thread_with_existing(
    client: ChanClient,
    store: Option<ArchiveStore>,
    existing_in_ram: Option<Thread>,
    tab_id: TabId,
    board_code: &str,
    thread_no: u64,
) -> PluginTask<Message> {
    let b = board_code.to_string();
    PluginTask::perform(
        async move {
            let res = client
                .fetch_thread_with_existing_and_priority(
                    &b,
                    thread_no,
                    store.as_ref(),
                    existing_in_ram,
                    RequestPriority::Interactive,
                )
                .await
                .map_err(crate::model::api::ChanTaskError::from);
            if let (Ok(thread), Some(s)) = (&res, store) {
                let b_warm = b.clone();
                let posts = thread.posts.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    for p in &posts {
                        if p.has_file() {
                            let _ = s.resolve_thread_thumbnail(&b_warm, thread_no, p);
                        }
                    }
                })
                .await;
            }
            res
        },
        move |result| Message::ThreadLoaded { tab_id, result },
    )
}

pub fn fetch_thread_from_post_url(
    client: ChanClient,
    store: Option<ArchiveStore>,
    tab_id: TabId,
    board_code: &str,
    post_no: u64,
) -> PluginTask<Message> {
    let b = board_code.to_string();
    PluginTask::perform(
        async move {
            let resolved_thread_no = match client
                .resolve_post_thread_no(
                    &b,
                    post_no,
                    store.as_ref(),
                    crate::model::api::RequestPriority::Interactive,
                )
                .await
            {
                Ok(t_no) => t_no,
                Err(e) if e.is_cloudflare_challenge() => {
                    return (b, post_no, Err(crate::model::api::ChanTaskError::from(e)));
                }
                Err(_) => post_no,
            };
            let res = client
                .fetch_thread(&b, resolved_thread_no, store.as_ref())
                .await
                .map_err(crate::model::api::ChanTaskError::from);
            if let (Ok(thread), Some(s)) = (&res, store) {
                let b_warm = b.clone();
                let posts = thread.posts.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    for p in &posts {
                        if p.has_file() {
                            let _ = s.resolve_thread_thumbnail(&b_warm, resolved_thread_no, p);
                        }
                    }
                })
                .await;
            }
            (b, resolved_thread_no, res)
        },
        move |(board_code, resolved_thread_no, result)| Message::ArchivePostThreadResolved {
            tab_id,
            board_code,
            post_no,
            resolved_thread_no,
            result,
        },
    )
}

#[allow(clippy::too_many_arguments)]
pub fn resolve_and_fetch_cross_quote(
    client: ChanClient,
    store: Option<ArchiveStore>,
    tab_id: TabId,
    child_key: u64,
    board_code: String,
    known_thread_no: Option<u64>,
    post_key: u64,
    existing_in_ram: Option<Thread>,
    force_refresh: bool,
    priority: RequestPriority,
) -> PluginTask<Message> {
    let clean_board = ArchiveStore::clean_board(&board_code);
    PluginTask::perform(
        async move {
            let raw_no = decode_archive_subpost_key(post_key)
                .map(|(n, _)| n)
                .unwrap_or(post_key);

            let resolved_thread_no = match known_thread_no.filter(|&t| t > 0) {
                Some(t_no) => t_no,
                None => {
                    if client.is_fixture() {
                        raw_no
                    } else {
                        match client
                            .resolve_post_thread_no(&clean_board, post_key, store.as_ref(), priority)
                            .await
                        {
                            Ok(t_no) => t_no,
                            Err(e) => {
                                if let Some((domain, url, _)) = e.cloudflare_challenge_details() {
                                    return (
                                        clean_board,
                                        CrossQuoteFetchOutcome::CloudflareChallenge {
                                            thread_no: None,
                                            domain: domain.to_string(),
                                            url: url.to_string(),
                                        },
                                    );
                                }
                                return (clean_board, CrossQuoteFetchOutcome::NotFound);
                            }
                        }
                    }
                }
            };

            match client
                .fetch_thread_for_cross_quote(
                    &clean_board,
                    resolved_thread_no,
                    post_key,
                    store.as_ref(),
                    existing_in_ram,
                    force_refresh,
                    priority,
                )
                .await
            {
                Ok(thread) if thread.find_post(post_key).is_some() => {
                    let board_you_posts = if let Some(s) = store {
                        let b_you = clean_board.clone();
                        tokio::task::spawn_blocking(move || s.get_user_posts_for_board(&b_you))
                            .await
                            .unwrap_or_default()
                    } else {
                        std::collections::HashMap::new()
                    };
                    (
                        clean_board,
                        CrossQuoteFetchOutcome::Resolved {
                            thread_no: resolved_thread_no,
                            thread,
                            board_you_posts,
                        },
                    )
                }
                Err(e) => {
                    if let Some((domain, url, _)) = e.cloudflare_challenge_details() {
                        (
                            clean_board,
                            CrossQuoteFetchOutcome::CloudflareChallenge {
                                thread_no: Some(resolved_thread_no),
                                domain: domain.to_string(),
                                url: url.to_string(),
                            },
                        )
                    } else {
                        (clean_board, CrossQuoteFetchOutcome::NotFound)
                    }
                }
                _ => (clean_board, CrossQuoteFetchOutcome::NotFound),
            }
        },
        move |(board_code, outcome)| Message::CrossQuoteResolved {
            tab_id,
            child_key,
            board_code,
            post_key,
            outcome,
        },
    )
}

pub fn resolve_cross_thread_right_click(
    client: ChanClient,
    store: Option<ArchiveStore>,
    source_tab_id: TabId,
    board_code: String,
    post_key: u64,
) -> PluginTask<Message> {
    PluginTask::perform(
        async move {
            let clean_board = ArchiveStore::clean_board(&board_code);
            let raw_no = decode_archive_subpost_key(post_key)
                .map(|(n, _)| n)
                .unwrap_or(post_key);
            let resolved_thread_no = client
                .resolve_post_thread_no(
                    &clean_board,
                    raw_no,
                    store.as_ref(),
                    RequestPriority::Interactive,
                )
                .await
                .ok();
            (clean_board, resolved_thread_no)
        },
        move |(board_code, resolved_thread_no)| Message::CrossThreadRightClickResolved {
            source_tab_id,
            board_code,
            post_key,
            resolved_thread_no,
        },
    )
}

pub fn fetch_container(
    client: ChanClient,
    store: Option<ArchiveStore>,
    target_tab_id: TabId,
    threads: Vec<ChildThreadInfo>,
) -> PluginTask<Message> {
    PluginTask::perform(
        async move {
            let mut handles = Vec::with_capacity(threads.len());
            for t in threads {
                let c = client.for_tab(t.is_private || client.is_private_scope());
                let child_store = if t.is_private { None } else { store.clone() };
                handles.push(tokio::spawn(async move {
                    c.fetch_thread(&t.board_code, t.thread_no, child_store.as_ref())
                        .await
                        .ok()
                        .map(|thread| (t.board_code, t.thread_no, thread))
                }));
            }
            let mut fetched = Vec::with_capacity(handles.len());
            for h in handles {
                if let Ok(Some(item)) = h.await {
                    fetched.push(item);
                }
            }
            tokio::task::spawn_blocking(move || {
                crate::model::session::TabSession::build_merged_posts(fetched)
            })
            .await
            .map_err(|e| e.to_string())
        },
        move |result| Message::MergedLoaded {
            tab_id: target_tab_id,
            result,
        },
    )
}

pub fn fetch_archive_threads(
    store: ArchiveStore,
    tab_id: TabId,
    board_code: Option<String>,
) -> PluginTask<Message> {
    PluginTask::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                store.list_indexed_threads(board_code.as_deref(), Some(1000), None)
            })
            .await
            .map_err(|e| e.to_string())?
        },
        move |result| Message::ArchiveThreadsLoaded { tab_id, result },
    )
}

pub fn rescan_archive_task(
    store: ArchiveStore,
    tab_id: TabId,
    board_code: Option<String>,
    clean_rebuild: bool,
) -> PluginTask<Message> {
    PluginTask::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                store.rescan_and_list_indexed_threads(board_code.as_deref(), clean_rebuild)
            })
            .await
            .map_err(|e| e.to_string())?
        },
        move |result| Message::ArchiveRescanComplete { tab_id, result },
    )
}
