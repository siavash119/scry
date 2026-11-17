use bough_core::MediaKey;
use iced::Task;

use crate::gui::app::message::Message;
use crate::model::api::client::ChanClient;
use crate::model::api::post::Post;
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
    if let Some(existing) =
        client.resolve_thread_media(store.as_ref(), &board_code, thread_no, &post)
    {
        return (post.no, Ok(existing));
    }

    let clean_board = ArchiveStore::clean_board(&board_code);
    let filename = ArchiveStore::post_original_filename(&post);
    let tim = post.tim.unwrap_or(post.no);
    let ext = post.ext.as_deref().unwrap_or(".jpg");
    let remote_url = client.site.image_url(&clean_board, tim, ext);
    let eff_op_time = if op_time > 0 { op_time } else { post.time };
    match client
        .download_and_save_original(
            &clean_board,
            thread_no,
            eff_op_time,
            &remote_url,
            &filename,
            store.as_ref(),
        )
        .await
    {
        Ok(key) => (post.no, Ok(key)),
        Err(e) => (post.no, Err(e.to_string())),
    }
}

pub fn load_media_clipboard_content(
    client: &ChanClient,
    store: Option<&ArchiveStore>,
    key: &MediaKey,
) -> Result<iced::clipboard::Content, String> {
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
            let raw_pixels = rgba.into_raw();
            if let iced::advanced::image::Handle::Rgba {
                pixels,
                width,
                height,
                ..
            } = iced::advanced::image::Handle::from_rgba(width, height, raw_pixels)
            {
                return Ok(iced::clipboard::Content::Image(iced::clipboard::Image {
                    rgba: pixels,
                    size: iced::Size::new(width, height),
                }));
            }
        }
    }

    let Some(disk_path) = key.as_disk_path() else {
        return Err("Cannot copy private non-raster media file path to clipboard".to_string());
    };

    Ok(iced::clipboard::Content::Files(vec![
        disk_path.to_path_buf(),
    ]))
}

pub async fn download_and_load_clipboard_media(
    client: ChanClient,
    store: Option<ArchiveStore>,
    board_code: String,
    thread_no: u64,
    op_time: u64,
    post: Post,
) -> (u64, Result<MediaKey, String>, Option<iced::clipboard::Content>) {
    let (post_no, result) = download_thread_post_original(
        client.clone(),
        store.clone(),
        board_code,
        thread_no,
        op_time,
        post,
    )
    .await;
    let clipboard_content = match &result {
        Ok(key) => {
            let key_cloned = key.clone();
            tokio::task::spawn_blocking(move || {
                load_media_clipboard_content(&client, store.as_ref(), &key_cloned).ok()
            })
            .await
            .ok()
            .flatten()
        }
        Err(_) => None,
    };
    (post_no, result, clipboard_content)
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
    let (post_no, result) =
        download_thread_post_original(client, store, board_code, thread_no, op_time, post).await;
    if let Ok(ref key) = result
        && let Some(disk_path) = key.as_disk_path()
    {
        let _ = bough_iced::open_native_media_player(&disk_path.to_string_lossy(), is_sandboxed);
    }
    (post_no, result)
}

pub fn fetch_board(
    client: ChanClient,
    store: Option<ArchiveStore>,
    tab_id: TabId,
    board_code: &str,
    page: u32,
) -> Task<Message> {
    let b = board_code.to_string();
    Task::perform(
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
) -> Task<Message> {
    let b = board_code.to_string();
    Task::perform(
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
) -> Task<Message> {
    let b = board_code.to_string();
    Task::perform(
        async move {
            let res = client
                .fetch_thread(&b, thread_no, store.as_ref())
                .await
                .map_err(|e| e.to_string());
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

pub fn fetch_container(
    client: ChanClient,
    store: Option<ArchiveStore>,
    target_tab_id: TabId,
    threads: Vec<ChildThreadInfo>,
) -> Task<Message> {
    Task::perform(
        async move {
            let futs = threads.into_iter().map(|t| {
                let c = client.clone();
                let child_store = if t.is_private { None } else { store.clone() };
                async move {
                    c.fetch_thread(&t.board_code, t.thread_no, child_store.as_ref())
                        .await
                        .ok()
                        .map(|thread| (t.board_code, t.thread_no, thread))
                }
            });
            let fetched: Vec<_> = iced::futures::future::join_all(futs)
                .await
                .into_iter()
                .flatten()
                .collect();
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
) -> Task<Message> {
    Task::perform(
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
) -> Task<Message> {
    Task::perform(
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
