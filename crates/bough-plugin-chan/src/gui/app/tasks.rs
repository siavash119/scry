use std::path::PathBuf;
use iced::Task;

use crate::gui::app::message::Message;
use crate::model::api::client::ChanClient;
use crate::model::api::endpoint::ChanSite;
use crate::model::api::post::Post;
use crate::model::archive_store::ArchiveStore;
use crate::model::tab::{ChanTabTreeExt, TabId, TabTree};

pub async fn download_thread_post_original(
    storage_dir: PathBuf,
    board_code: String,
    thread_no: u64,
    post: Post,
) -> (u64, Result<PathBuf, String>) {
    let store = ArchiveStore::new(&storage_dir);
    if let Some(existing) = store.get_existing_thread_media(&board_code, thread_no, &post) {
        return (post.no, Ok(existing));
    }

    let clean_board = ArchiveStore::clean_board(&board_code);
    let filename = ArchiveStore::post_original_filename(&post);
    let tim = post.tim.unwrap_or(post.no);
    let ext = post.ext.as_deref().unwrap_or(".jpg");
    let client = ChanClient::default();
    let remote_url = client.site.image_url(&clean_board, tim, ext);
    match client
        .download_and_save_original(&clean_board, thread_no, &remote_url, &filename, &storage_dir)
        .await
    {
        Ok(path) => (post.no, Ok(path)),
        Err(e) => (post.no, Err(e.to_string())),
    }
}

pub fn load_media_clipboard_content(path: &std::path::Path) -> Result<iced::clipboard::Content, String> {
    if !ArchiveStore::is_real_media_file(path) {
        return Err("Media file does not exist or is invalid".to_string());
    }

    let is_raster = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "gif" | "webp"
            )
        })
        .unwrap_or(false);

    if is_raster {
        let decoded = if let Some(bytes) = ArchiveStore::get_private_media_bytes(path) {
            image::load_from_memory(&bytes).ok()
        } else {
            image::open(path).ok()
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

    if ArchiveStore::is_private_path(path) {
        return Err("Cannot copy private non-raster media file path to clipboard".to_string());
    }

    Ok(iced::clipboard::Content::Files(vec![path.to_path_buf()]))
}

pub async fn download_and_load_clipboard_media(
    storage_dir: PathBuf,
    board_code: String,
    thread_no: u64,
    post: Post,
) -> (u64, Result<PathBuf, String>, Option<iced::clipboard::Content>) {
    let (post_no, result) =
        download_thread_post_original(storage_dir, board_code, thread_no, post).await;
    let clipboard_content = match &result {
        Ok(path) => {
            let path_cloned = path.clone();
            tokio::task::spawn_blocking(move || load_media_clipboard_content(&path_cloned).ok())
                .await
                .ok()
                .flatten()
        }
        Err(_) => None,
    };
    (post_no, result, clipboard_content)
}

pub async fn download_and_open_video(
    storage_dir: PathBuf,
    board_code: String,
    thread_no: u64,
    post: Post,
) -> (u64, Result<PathBuf, String>) {
    let store = ArchiveStore::new(&storage_dir);
    if let Some(existing) = store.get_existing_thread_media(&board_code, thread_no, &post) {
        let _ = crate::gui::video::open_native_player(&existing.to_string_lossy());
        return (post.no, Ok(existing));
    }

    let clean_board = ArchiveStore::clean_board(&board_code);
    let filename = ArchiveStore::post_original_filename(&post);
    let tim = post.tim.unwrap_or(post.no);
    let ext = post.ext.as_deref().unwrap_or(".jpg");
    let client = ChanClient::default();
    let remote_url = client.site.image_url(&clean_board, tim, ext);
    match client
        .download_and_save_original(&clean_board, thread_no, &remote_url, &filename, &storage_dir)
        .await
    {
        Ok(path) => {
            let _ = crate::gui::video::open_native_player(&path.to_string_lossy());
            (post.no, Ok(path))
        }
        Err(e) => (post.no, Err(e.to_string())),
    }
}

pub fn fetch_board(
    tab_id: TabId,
    board_code: &str,
    page: u32,
    storage_dir: Option<PathBuf>,
) -> Task<Message> {
    let b = board_code.to_string();
    Task::perform(
        async move {
            let client = ChanClient::new(ChanSite::four_chan());
            let res = client
                .fetch_index_page(&b, page, storage_dir.as_deref())
                .await
                .map_err(|e| e.to_string());
            if let (Ok(index), Some(dir)) = (&res, storage_dir) {
                let b_warm = b.clone();
                let ops: Vec<Post> = index
                    .threads
                    .iter()
                    .filter_map(|t| t.op().cloned())
                    .collect();
                let _ = tokio::task::spawn_blocking(move || {
                    let store = ArchiveStore::new(dir);
                    for op in &ops {
                        if op.has_file() {
                            let _ = store.resolve_board_thumbnail(&b_warm, op);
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
    tab_id: TabId,
    board_code: &str,
    storage_dir: Option<PathBuf>,
) -> Task<Message> {
    let b = board_code.to_string();
    Task::perform(
        async move {
            let client = ChanClient::new(ChanSite::four_chan());
            client
                .fetch_catalog(&b, storage_dir.as_deref())
                .await
                .map_err(|e| e.to_string())
        },
        move |result| Message::CatalogLoaded { tab_id, result },
    )
}

pub fn fetch_thread(
    tab_id: TabId,
    board_code: &str,
    thread_no: u64,
    storage_dir: Option<PathBuf>,
) -> Task<Message> {
    let b = board_code.to_string();
    Task::perform(
        async move {
            let client = ChanClient::new(ChanSite::four_chan());
            let res = client
                .fetch_thread(&b, thread_no, storage_dir.as_deref())
                .await
                .map_err(|e| e.to_string());
            if let (Ok(thread), Some(dir)) = (&res, storage_dir) {
                let b_warm = b.clone();
                let posts = thread.posts.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    let store = ArchiveStore::new(dir);
                    for p in &posts {
                        if p.has_file() {
                            let _ = store.resolve_thread_thumbnail(&b_warm, thread_no, p);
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
    target_tab_id: TabId,
    tab_tree: &TabTree,
    container_id: TabId,
    storage_dir: Option<PathBuf>,
) -> Task<Message> {
    let threads = tab_tree.collect_child_threads(container_id);
    Task::perform(
        async move {
            let client = ChanClient::new(ChanSite::four_chan());
            let futs = threads.into_iter().map(|t| {
                let c = client.clone();
                let s_dir = if t.is_private {
                    None
                } else {
                    storage_dir.clone()
                };
                async move {
                    c.fetch_thread(&t.board_code, t.thread_no, s_dir.as_deref())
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
                crate::model::session::TabSession::<()>::build_merged_posts(fetched)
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
    tab_id: TabId,
    board_code: Option<String>,
    storage_dir: PathBuf,
) -> Task<Message> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                ArchiveStore::new(&storage_dir).list_indexed_threads(
                    board_code.as_deref(),
                    Some(1000),
                    None,
                )
            })
            .await
            .map_err(|e| e.to_string())?
        },
        move |result| Message::ArchiveThreadsLoaded { tab_id, result },
    )
}

pub fn rescan_archive_task(
    tab_id: TabId,
    board_code: Option<String>,
    storage_dir: PathBuf,
    clean_rebuild: bool,
) -> Task<Message> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                ArchiveStore::new(&storage_dir)
                    .rescan_and_list_indexed_threads(board_code.as_deref(), clean_rebuild)
            })
            .await
            .map_err(|e| e.to_string())?
        },
        move |result| Message::ArchiveRescanComplete { tab_id, result },
    )
}
