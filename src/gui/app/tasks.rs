use std::path::PathBuf;
use iced::Task;

use crate::gui::app::message::Message;
use crate::gui::components::container_merged_view::MergedPostItem;
use crate::model::api::client::{find_thread_archive_dir, is_real_media_file, thread_archive_dir, ChanClient};
use crate::model::api::endpoint::ChanSite;
use crate::model::api::post::Post;
use crate::model::tab::{TabId, TabTree};

pub async fn download_thread_post_original(
    storage_dir: PathBuf,
    board_code: String,
    thread_no: u64,
    post: Post,
) -> (u64, Result<PathBuf, String>) {
    let clean_board = board_code.trim_matches('/').to_lowercase();
    let tim = post.tim.unwrap_or(post.no);
    let ext = post.ext.as_deref().unwrap_or(".jpg");
    let clean_ext = if ext.starts_with('.') {
        ext.to_string()
    } else {
        format!(".{}", ext)
    };
    let filename = format!("{}{}", tim, clean_ext);
    let target = find_thread_archive_dir(&storage_dir, &clean_board, thread_no)
        .unwrap_or_else(|| thread_archive_dir(&storage_dir, &clean_board, post.time, thread_no))
        .join(&filename);

    if target.exists() && is_real_media_file(&target) {
        return (post.no, Ok(target));
    }

    let client = ChanClient::default();
    let remote_url = format!("https://i.4cdn.org/{}/{}", clean_board, filename);
    match client.download_and_save_original(&clean_board, thread_no, &remote_url, &filename, &storage_dir).await {
        Ok(path) => (post.no, Ok(path)),
        Err(e) => (post.no, Err(e.to_string())),
    }
}

pub fn load_media_clipboard_content(path: &std::path::Path) -> Result<iced::clipboard::Content, String> {
    if !path.exists() || !is_real_media_file(path) {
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

    if is_raster
        && let Ok(dyn_img) = image::open(path) {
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

    Ok(iced::clipboard::Content::Files(vec![path.to_path_buf()]))
}

pub async fn download_and_load_clipboard_media(
    storage_dir: PathBuf,
    board_code: String,
    thread_no: u64,
    post: Post,
) -> (u64, Result<PathBuf, String>, Option<iced::clipboard::Content>) {
    let (post_no, result) = download_thread_post_original(storage_dir, board_code, thread_no, post).await;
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
    let clean_board = board_code.trim_matches('/').to_lowercase();
    let tim = post.tim.unwrap_or(post.no);
    let ext = post.ext.as_deref().unwrap_or(".webm");
    let clean_ext = if ext.starts_with('.') {
        ext.to_string()
    } else {
        format!(".{}", ext)
    };
    let filename = format!("{}{}", tim, clean_ext);
    let target = find_thread_archive_dir(&storage_dir, &clean_board, thread_no)
        .unwrap_or_else(|| thread_archive_dir(&storage_dir, &clean_board, post.time, thread_no))
        .join(&filename);

    if target.exists() && is_real_media_file(&target) {
        let _ = crate::gui::video::open_native_player(&target.to_string_lossy());
        return (post.no, Ok(target));
    }

    let client = ChanClient::default();
    let remote_url = format!("https://i.4cdn.org/{}/{}", clean_board, filename);
    match client.download_and_save_original(&clean_board, thread_no, &remote_url, &filename, &storage_dir).await {
        Ok(path) => {
            let _ = crate::gui::video::open_native_player(&path.to_string_lossy());
            (post.no, Ok(path))
        }
        Err(e) => (post.no, Err(e.to_string())),
    }
}

pub fn fetch_board(tab_id: TabId, board_code: &str, page: u32, storage_dir: PathBuf) -> Task<Message> {
    let b = board_code.to_string();
    Task::perform(
        async move {
            let client = ChanClient::new(ChanSite::four_chan());
            client.fetch_index_page(&b, page, Some(&storage_dir)).await.map_err(|e| e.to_string())
        },
        move |result| Message::BoardLoaded { tab_id, result },
    )
}

pub fn fetch_catalog(tab_id: TabId, board_code: &str, storage_dir: PathBuf) -> Task<Message> {
    let b = board_code.to_string();
    Task::perform(
        async move {
            let client = ChanClient::new(ChanSite::four_chan());
            client.fetch_catalog(&b, Some(&storage_dir)).await.map_err(|e| e.to_string())
        },
        move |result| Message::CatalogLoaded { tab_id, result },
    )
}

pub fn fetch_thread(tab_id: TabId, board_code: &str, thread_no: u64, storage_dir: PathBuf) -> Task<Message> {
    let b = board_code.to_string();
    Task::perform(
        async move {
            let client = ChanClient::new(ChanSite::four_chan());
            client.fetch_thread(&b, thread_no, Some(&storage_dir)).await.map_err(|e| e.to_string())
        },
        move |result| Message::ThreadLoaded { tab_id, result },
    )
}

pub fn fetch_container(target_tab_id: TabId, tab_tree: &TabTree, container_id: TabId, storage_dir: PathBuf) -> Task<Message> {
    let threads = tab_tree.collect_child_threads(container_id);
    Task::perform(
        async move {
            let client = ChanClient::new(ChanSite::four_chan());
            let mut combined: Vec<MergedPostItem> = Vec::new();
            for t in threads {
                if let Ok(thread) = client.fetch_thread(&t.board_code, t.thread_no, Some(&storage_dir)).await {
                    for post in thread.posts {
                        combined.push(MergedPostItem {
                            post,
                            board_code: t.board_code.clone(),
                            thread_no: t.thread_no,
                        });
                    }
                }
            }
            combined.sort_by_key(|i| i.post.time);
            combined.dedup_by_key(|i| (i.board_code.clone(), i.thread_no, i.post.no));
            Ok(combined)
        },
        move |result| Message::MergedLoaded { tab_id: target_tab_id, result },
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
                let db = crate::model::db::ArchiveDatabase::open_or_create(&storage_dir)
                    .map_err(|e| e.to_string())?;
                let threads = db
                    .list_threads(board_code.as_deref(), Some(1000), None)
                    .map_err(|e| e.to_string())?;
                let boards = db.list_boards().unwrap_or_default();
                Ok((threads, boards))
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
                let mut db = crate::model::db::ArchiveDatabase::open_or_create(&storage_dir)
                    .map_err(|e| e.to_string())?;
                let report = db
                    .rescan_archive(&storage_dir, clean_rebuild)
                    .map_err(|e| e.to_string())?;
                let threads = db
                    .list_threads(board_code.as_deref(), Some(1000), None)
                    .map_err(|e| e.to_string())?;
                let boards = db.list_boards().unwrap_or_default();
                Ok((report, threads, boards))
            })
            .await
            .map_err(|e| e.to_string())?
        },
        move |result| Message::ArchiveRescanComplete { tab_id, result },
    )
}
