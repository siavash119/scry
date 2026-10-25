use std::path::{Path, PathBuf};
use crate::model::api::client::{
    board_index_thumbnails_dir, spawn_background_media_download, thread_archive_dir,
    thread_thumbnails_dir, year_month_from_timestamp,
};
use crate::model::api::post::Post;

/// Resolves or starts background download for a post's thumbnail in a thread.
pub fn resolve_thread_thumbnail(
    storage_dir: &Path,
    board_code: &str,
    thread_no: u64,
    post: &Post,
) -> Option<PathBuf> {
    if !post.has_file() {
        return None;
    }
    let tim = post.tim.unwrap_or(post.no);
    let clean_board = board_code.trim_matches('/').to_lowercase();
    let thumb_dir = thread_thumbnails_dir(storage_dir, &clean_board, thread_no);
    let jpg_thumb = thumb_dir.join(format!("{}s.jpg", tim));
    let png_thumb = thumb_dir.join(format!("{}s.png", tim));
    let legacy_thumb = thread_archive_dir(storage_dir, &clean_board, thread_no).join(format!("{}s.jpg", tim));

    if jpg_thumb.exists() && jpg_thumb.metadata().map(|m| m.len() > 64).unwrap_or(false) {
        Some(jpg_thumb)
    } else if png_thumb.exists() && png_thumb.metadata().map(|m| m.len() > 64).unwrap_or(false) {
        Some(png_thumb)
    } else if legacy_thumb.exists() && legacy_thumb.metadata().map(|m| m.len() > 64).unwrap_or(false) {
        Some(legacy_thumb)
    } else {
        let fname = format!("{}s.jpg", tim);
        spawn_background_media_download(&clean_board, &fname, &jpg_thumb);
        None
    }
}

/// Checks if full-size media exists locally on disk without initiating any download.
pub fn get_existing_thread_media(
    storage_dir: &Path,
    board_code: &str,
    thread_no: u64,
    post: &Post,
) -> (Option<PathBuf>, String) {
    let clean_board = board_code.trim_matches('/').to_lowercase();
    let tim = post.tim.unwrap_or(post.no);
    let ext = post.ext.as_deref().unwrap_or(".jpg");
    let clean_ext = if ext.starts_with('.') {
        ext.to_string()
    } else {
        format!(".{}", ext)
    };
    let fname = format!("{}{}", tim, clean_ext);
    let target = thread_archive_dir(storage_dir, &clean_board, thread_no).join(&fname);
    let remote_url = format!("https://i.4cdn.org/{}/{}", clean_board, fname);

    if target.exists() && target.metadata().map(|m| m.len() > 64).unwrap_or(false) {
        (Some(target), remote_url)
    } else {
        (None, remote_url)
    }
}

/// Resolves or starts background download for full-size media (image or video).
pub fn resolve_thread_media(
    storage_dir: &Path,
    board_code: &str,
    thread_no: u64,
    post: &Post,
) -> (Option<PathBuf>, String) {
    let clean_board = board_code.trim_matches('/').to_lowercase();
    let tim = post.tim.unwrap_or(post.no);
    let ext = post.ext.as_deref().unwrap_or(".jpg");
    let clean_ext = if ext.starts_with('.') {
        ext.to_string()
    } else {
        format!(".{}", ext)
    };
    let fname = format!("{}{}", tim, clean_ext);
    let target = thread_archive_dir(storage_dir, &clean_board, thread_no).join(&fname);
    let remote_url = format!("https://i.4cdn.org/{}/{}", clean_board, fname);

    if target.exists() && target.metadata().map(|m| m.len() > 64).unwrap_or(false) {
        (Some(target), remote_url)
    } else {
        spawn_background_media_download(&clean_board, &fname, &target);
        (None, remote_url)
    }
}

/// Resolves or starts background download for an OP post's thumbnail on a board page.
pub fn resolve_board_thumbnail(
    storage_dir: &Path,
    board_code: &str,
    op: &Post,
) -> Option<PathBuf> {
    if !op.has_file() {
        return None;
    }
    let tim = op.tim.unwrap_or(op.no);
    let clean_board = board_code.trim_matches('/').to_lowercase();
    let ym = year_month_from_timestamp(op.time);
    let thumb_dir = board_index_thumbnails_dir(storage_dir, &clean_board, &ym);
    let target = thumb_dir.join(format!("{}s.jpg", tim));

    if target.exists() && target.metadata().map(|m| m.len() > 64).unwrap_or(false) {
        Some(target)
    } else {
        let fname = format!("{}s.jpg", tim);
        spawn_background_media_download(&clean_board, &fname, &target);
        None
    }
}
