//! Toolkit-free asynchronous Tokio tasks (`PluginTask<Message>`) and media clipboard loaders.

use std::sync::Arc;

use bough_core::MediaKey;
use bough_runtime::{
    ClipboardPayload, PluginTask, open_ephemeral_media_player, open_native_media_player,
};

use crate::core::message::{
    CrossQuoteFetchOutcome, Message, PreparedBoardData, PreparedCatalogData, PreparedMergedData,
    PreparedThreadData, PreparedThreadError,
};
use crate::model::api::{CatalogExt, ChanTaskError, RequestPriority};
use crate::model::api::client::ChanClient;
use crate::model::api::post::{Post, Thread, decode_archive_subpost_key};
use crate::model::archive_store::ArchiveStore;
use crate::model::tab::{ChanRoute, ChildThreadInfo, TabId, TabKind};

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

async fn prepare_thread_fetch_result(
    board_code: String,
    thread_no: u64,
    store: Option<ArchiveStore>,
    res: Result<Thread, ChanTaskError>,
) -> Result<PreparedThreadData, PreparedThreadError> {
    let join_res = tokio::task::spawn_blocking(move || match res {
        Ok(thread) => {
            thread.warm_index();
            let board_you_posts = if let Some(s) = store {
                let clean_b = ArchiveStore::clean_board(&board_code);
                for p in &thread.posts {
                    if p.has_file() {
                        let _ = s.resolve_thread_thumbnail(&clean_b, thread_no, p);
                    }
                }
                let mut b_map = s.get_user_posts_for_board(&clean_b);
                b_map.extend(s.get_user_posts_for_thread(&clean_b, thread_no));
                Some(b_map)
            } else {
                None
            };
            Ok(PreparedThreadData {
                thread,
                board_you_posts,
            })
        }
        Err(error) => {
            let fallback_cached = if error.is_not_found()
                && let Some(s) = store
            {
                let clean_b = ArchiveStore::clean_board(&board_code);
                s.load_thread(&clean_b, thread_no).map(|cached| {
                    cached.warm_index();
                    for p in &cached.posts {
                        if p.has_file() {
                            let _ = s.resolve_thread_thumbnail(&clean_b, thread_no, p);
                        }
                    }
                    let mut b_map = s.get_user_posts_for_board(&clean_b);
                    b_map.extend(s.get_user_posts_for_thread(&clean_b, thread_no));
                    Box::new(PreparedThreadData {
                        thread: cached,
                        board_you_posts: Some(b_map),
                    })
                })
            } else {
                None
            };
            Err(PreparedThreadError {
                error,
                fallback_cached,
            })
        }
    })
    .await;

    match join_res {
        Ok(prepared) => prepared,
        Err(join_err) => Err(PreparedThreadError {
            error: ChanTaskError::Other(join_err.to_string()),
            fallback_cached: None,
        }),
    }
}

pub fn fetch_board(
    client: ChanClient,
    store: Option<ArchiveStore>,
    tab_id: TabId,
    board_code: &str,
    page: u32,
) -> PluginTask<Message> {
    let clean_b = ArchiveStore::clean_board(board_code);
    let b_for_msg = clean_b.clone();
    PluginTask::perform(
        async move {
            let index = client
                .fetch_index_page(&clean_b, page, store.as_ref())
                .await
                .map_err(|e| e.to_string())?;
            tokio::task::spawn_blocking(move || {
                for thread in &index.threads {
                    thread.warm_index();
                }
                let board_you_posts = if let Some(s) = store {
                    for thread in &index.threads {
                        for post in &thread.posts {
                            if post.has_file() {
                                let _ = s.resolve_board_thumbnail(&clean_b, post);
                            }
                        }
                    }
                    Some(s.get_user_posts_for_board(&clean_b))
                } else {
                    None
                };
                PreparedBoardData {
                    page: index,
                    board_you_posts,
                }
            })
            .await
            .map_err(|e| e.to_string())
        },
        move |result| Message::PreparedBoardLoaded {
            tab_id,
            board_code: b_for_msg,
            page,
            result,
        },
    )
}

pub fn fetch_catalog(
    client: ChanClient,
    store: Option<ArchiveStore>,
    tab_id: TabId,
    board_code: &str,
) -> PluginTask<Message> {
    let clean_b = ArchiveStore::clean_board(board_code);
    let b_for_msg = clean_b.clone();
    PluginTask::perform(
        async move {
            let catalog = client
                .fetch_catalog(&clean_b, store.as_ref())
                .await
                .map_err(|e| e.to_string())?;
            tokio::task::spawn_blocking(move || {
                let threads: Vec<_> = CatalogExt::all_threads(catalog.as_slice())
                    .into_iter()
                    .cloned()
                    .collect();
                let board_you_posts = if let Some(s) = store {
                    for ct in &threads {
                        s.probe_catalog_thumbnail(&clean_b, ct);
                    }
                    Some(s.get_user_posts_for_board(&clean_b))
                } else {
                    None
                };
                PreparedCatalogData {
                    threads,
                    board_you_posts,
                }
            })
            .await
            .map_err(|e| e.to_string())
        },
        move |result| Message::PreparedCatalogLoaded {
            tab_id,
            board_code: b_for_msg,
            result,
        },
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
    fetch_thread_with_existing_and_mode(
        client,
        store,
        existing_in_ram,
        tab_id,
        board_code,
        thread_no,
        RequestPriority::Interactive,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn fetch_thread_auto_update(
    client: ChanClient,
    store: Option<ArchiveStore>,
    existing_in_ram: Option<Thread>,
    tab_id: TabId,
    board_code: &str,
    thread_no: u64,
    priority: RequestPriority,
) -> PluginTask<Message> {
    fetch_thread_with_existing_and_mode(
        client,
        store,
        existing_in_ram,
        tab_id,
        board_code,
        thread_no,
        priority,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn fetch_thread_with_existing_and_mode(
    client: ChanClient,
    store: Option<ArchiveStore>,
    existing_in_ram: Option<Thread>,
    tab_id: TabId,
    board_code: &str,
    thread_no: u64,
    priority: RequestPriority,
    is_auto_update: bool,
) -> PluginTask<Message> {
    let clean_b = ArchiveStore::clean_board(board_code);
    let b_for_msg = clean_b.clone();
    PluginTask::perform(
        async move {
            let res = client
                .fetch_thread_with_existing_and_priority(
                    &clean_b,
                    thread_no,
                    store.as_ref(),
                    existing_in_ram,
                    priority,
                )
                .await
                .map_err(ChanTaskError::from);
            prepare_thread_fetch_result(clean_b, thread_no, store, res).await
        },
        move |result| Message::PreparedThreadLoaded {
            tab_id,
            board_code: b_for_msg,
            thread_no,
            is_auto_update,
            result,
        },
    )
}

pub fn fetch_thread_from_post_url(
    client: ChanClient,
    store: Option<ArchiveStore>,
    tab_id: TabId,
    board_code: &str,
    post_no: u64,
) -> PluginTask<Message> {
    let clean_b = ArchiveStore::clean_board(board_code);
    PluginTask::perform(
        async move {
            let resolved_thread_no = match client
                .resolve_post_thread_no(
                    &clean_b,
                    post_no,
                    store.as_ref(),
                    RequestPriority::Interactive,
                )
                .await
            {
                Ok(t_no) => t_no,
                Err(e) if e.is_cloudflare_challenge() => {
                    return (
                        clean_b,
                        post_no,
                        Err(PreparedThreadError {
                            error: ChanTaskError::from(e),
                            fallback_cached: None,
                        }),
                    );
                }
                Err(_) => post_no,
            };
            let res = client
                .fetch_thread(&clean_b, resolved_thread_no, store.as_ref())
                .await
                .map_err(ChanTaskError::from);
            let prepared =
                prepare_thread_fetch_result(clean_b.clone(), resolved_thread_no, store, res).await;
            (clean_b, resolved_thread_no, prepared)
        },
        move |(board_code, resolved_thread_no, result)| Message::PreparedArchivePostThreadResolved {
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
                Ok(thread) => {
                    let b_you = clean_board.clone();
                    let prepared_opt = tokio::task::spawn_blocking(move || {
                        thread.warm_index();
                        thread.find_post(post_key)?;
                        let board_you_posts = if let Some(s) = store {
                            for p in &thread.posts {
                                if p.has_file() {
                                    let _ = s.resolve_thread_thumbnail(&b_you, resolved_thread_no, p);
                                }
                            }
                            let mut bm = s.get_user_posts_for_board(&b_you);
                            bm.extend(s.get_user_posts_for_thread(&b_you, resolved_thread_no));
                            bm
                        } else {
                            std::collections::HashMap::new()
                        };
                        Some((thread, board_you_posts))
                    })
                    .await
                    .ok()
                    .flatten();

                    match prepared_opt {
                        Some((thread, board_you_posts)) => (
                            clean_board,
                            CrossQuoteFetchOutcome::Resolved {
                                thread_no: resolved_thread_no,
                                thread,
                                board_you_posts,
                            },
                        ),
                        None => (clean_board, CrossQuoteFetchOutcome::NotFound),
                    }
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
    let expected_child_ids: Vec<TabId> = threads.iter().map(|t| t.tab_id).collect();
    let non_private_targets: Vec<(String, u64)> = threads
        .iter()
        .filter(|t| !t.is_private && !client.is_private_scope())
        .map(|t| (ArchiveStore::clean_board(&t.board_code), t.thread_no))
        .collect();
    PluginTask::perform(
        async move {
            let mut handles = Vec::with_capacity(threads.len());
            for t in threads {
                let is_priv = t.is_private || client.is_private_scope();
                let c = client.for_tab(is_priv);
                let child_store = if is_priv { None } else { store.clone() };
                handles.push(tokio::spawn(async move {
                    c.fetch_thread(&t.board_code, t.thread_no, child_store.as_ref())
                        .await
                        .ok()
                        .map(|thread| (t.board_code, t.thread_no, is_priv, thread))
                }));
            }
            let mut fetched = Vec::with_capacity(handles.len());
            for h in handles {
                if let Ok(Some(item)) = h.await {
                    fetched.push(item);
                }
            }
            tokio::task::spawn_blocking(move || {
                let mut public_threads = Vec::new();
                let mut for_merge = Vec::with_capacity(fetched.len());
                for (board_code, thread_no, is_priv, thread) in fetched {
                    thread.warm_index();
                    if !is_priv {
                        if let Some(ref s) = store {
                            let clean_b = ArchiveStore::clean_board(&board_code);
                            for p in &thread.posts {
                                if p.has_file() {
                                    let _ = s.resolve_thread_thumbnail(&clean_b, thread_no, p);
                                }
                            }
                        }
                        public_threads.push((
                            board_code.clone(),
                            thread_no,
                            Arc::new(thread.clone()),
                        ));
                    }
                    for_merge.push((board_code, thread_no, thread));
                }
                let per_board_you_posts = store.map(|s| {
                    let mut map: std::collections::HashMap<
                        String,
                        std::collections::HashMap<u64, String>,
                    > = std::collections::HashMap::new();
                    for (clean_b, thread_no) in non_private_targets {
                        if clean_b.is_empty() {
                            continue;
                        }
                        let entry = map
                            .entry(clean_b.clone())
                            .or_insert_with(|| s.get_user_posts_for_board(&clean_b));
                        entry.extend(s.get_user_posts_for_thread(&clean_b, thread_no));
                    }
                    map
                });
                let posts = crate::model::session::TabSession::build_merged_posts(for_merge);
                PreparedMergedData {
                    posts,
                    public_threads,
                    per_board_you_posts,
                }
            })
            .await
            .map_err(|e| e.to_string())
        },
        move |result| Message::PreparedMergedLoaded {
            tab_id: target_tab_id,
            expected_child_ids,
            result,
        },
    )
}

pub fn fetch_you_posts_for_tab(
    store: ArchiveStore,
    tab_id: TabId,
    expected_kind: TabKind,
    child_threads: Vec<ChildThreadInfo>,
) -> PluginTask<Message> {
    let expected_container_child_ids: Vec<TabId> =
        child_threads.iter().map(|c| c.tab_id).collect();
    let kind_for_worker = expected_kind.clone();
    PluginTask::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                let mut per_board: std::collections::HashMap<
                    String,
                    std::collections::HashMap<u64, String>,
                > = std::collections::HashMap::new();
                match &kind_for_worker {
                    TabKind::View(ChanRoute::Thread {
                        board_code,
                        thread_no,
                        ..
                    }) => {
                        let clean_b = ArchiveStore::clean_board(board_code);
                        if !clean_b.is_empty() {
                            let mut b_map = store.get_user_posts_for_board(&clean_b);
                            b_map.extend(store.get_user_posts_for_thread(&clean_b, *thread_no));
                            per_board.insert(clean_b, b_map);
                        }
                    }
                    TabKind::View(ChanRoute::Board { board_code, .. })
                    | TabKind::View(ChanRoute::Catalog { board_code, .. }) => {
                        let clean_b = ArchiveStore::clean_board(board_code);
                        if !clean_b.is_empty() {
                            per_board.insert(clean_b.clone(), store.get_user_posts_for_board(&clean_b));
                        }
                    }
                    TabKind::Container => {
                        for child in child_threads {
                            if child.is_private {
                                continue;
                            }
                            let clean_b = ArchiveStore::clean_board(&child.board_code);
                            if clean_b.is_empty() {
                                continue;
                            }
                            let entry = per_board
                                .entry(clean_b.clone())
                                .or_insert_with(|| store.get_user_posts_for_board(&clean_b));
                            entry.extend(store.get_user_posts_for_thread(&clean_b, child.thread_no));
                        }
                    }
                    _ => {}
                }
                per_board
            })
            .await
            .unwrap_or_default()
        },
        move |per_board_you_posts| Message::PreparedYouPostsLoaded {
            tab_id,
            expected_kind,
            expected_container_child_ids,
            per_board_you_posts,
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
