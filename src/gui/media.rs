use std::path::{Path, PathBuf};
use iced::Length;

use crate::model::api::client::spawn_background_media_download;
use crate::model::api::endpoint::ChanSite;
use crate::model::api::post::Post;
use crate::model::archive_store::ArchiveStore;

/// Resolves the local thumbnail path (`{tim}s.jpg`) for a post in a thread.
/// Checks `{storage_dir}/{board}/{YYYY-MM}/{thread_no}/thumbnails/{tim}s.jpg` (and promotes
/// any existing board-index thumbnail into the thread's `thumbnails/` folder).
/// If not yet downloaded locally, triggers a non-blocking background download.
pub fn resolve_thread_thumbnail(
    storage_dir: &Path,
    board: &str,
    thread_no: u64,
    post: &Post,
) -> Option<PathBuf> {
    if !post.has_file() {
        return None;
    }

    let store = ArchiveStore::new(storage_dir);
    if let Some(existing) = store.resolve_thread_thumbnail(board, thread_no, post) {
        return Some(existing);
    }

    let clean_board = ArchiveStore::clean_board(board);
    let tim = post.tim.unwrap_or(post.no);
    let thumb_name = format!("{}s.jpg", tim);
    let primary_thumb = store
        .resolve_thread_dir(&clean_board, post.time, thread_no)
        .join("thumbnails")
        .join(&thumb_name);

    spawn_background_media_download(&clean_board, &thumb_name, &primary_thumb);
    None
}

/// Checks if the full-resolution original media file (`{tim}{ext}`) already exists on disk
/// and passes magic-byte validation without triggering any network download.
pub fn get_existing_thread_media(
    storage_dir: &Path,
    board: &str,
    thread_no: u64,
    post: &Post,
) -> (Option<PathBuf>, String) {
    let clean_board = ArchiveStore::clean_board(board);
    let tim = post.tim.unwrap_or(post.no);
    let ext = post.ext.as_deref().unwrap_or(".jpg");
    let remote_url = ChanSite::four_chan().image_url(&clean_board, tim, ext);
    let existing = ArchiveStore::new(storage_dir).get_existing_thread_media(&clean_board, thread_no, post);
    (existing, remote_url)
}

/// Resolves or starts a non-blocking background download for full-size media (`{tim}{ext}`).
pub fn resolve_thread_media(
    storage_dir: &Path,
    board: &str,
    thread_no: u64,
    post: &Post,
) -> (Option<PathBuf>, String) {
    let clean_board = ArchiveStore::clean_board(board);
    let fname = ArchiveStore::post_original_filename(post);
    let tim = post.tim.unwrap_or(post.no);
    let ext = post.ext.as_deref().unwrap_or(".jpg");
    let remote_url = ChanSite::four_chan().image_url(&clean_board, tim, ext);
    let store = ArchiveStore::new(storage_dir);

    if let Some(existing) = store.get_existing_thread_media(&clean_board, thread_no, post) {
        (Some(existing), remote_url)
    } else {
        let target = store.post_original_path(&clean_board, thread_no, post);
        spawn_background_media_download(&clean_board, &fname, &target);
        (None, remote_url)
    }
}

/// Resolves the local thumbnail path for a board-index OP or preview post.
pub fn resolve_board_thumbnail(storage_dir: &Path, board: &str, op: &Post) -> Option<PathBuf> {
    if !op.has_file() {
        return None;
    }

    let store = ArchiveStore::new(storage_dir);
    if let Some(existing) = store.resolve_board_thumbnail(board, op) {
        return Some(existing);
    }

    let clean_board = ArchiveStore::clean_board(board);
    let tim = op.tim.unwrap_or(op.no);
    let ym = ArchiveStore::year_month_from_timestamp(op.time);
    let fname = format!("{}s.jpg", tim);
    let candidate = store.board_index_thumbnails_dir(&clean_board, &ym).join(&fname);

    spawn_background_media_download(&clean_board, &fname, &candidate);
    None
}

/// Calculates the display dimensions for a post thumbnail constrained to `max_size`.
pub fn calculate_thumbnail_size(
    tn_w: Option<u32>,
    tn_h: Option<u32>,
    orig_w: Option<u32>,
    orig_h: Option<u32>,
    max_size: f32,
) -> (Length, Length) {
    let (w, h) = match (tn_w, tn_h) {
        (Some(tw), Some(th)) if tw > 0 && th > 0 => (tw, th),
        _ => match (orig_w, orig_h) {
            (Some(ow), Some(oh)) if ow > 0 && oh > 0 => (ow, oh),
            _ => (125, 125),
        },
    };
    let wf = w as f32;
    let hf = h as f32;
    if wf >= hf {
        let scaled_h = (max_size * (hf / wf)).round().max(35.0);
        (Length::Fixed(max_size), Length::Fixed(scaled_h))
    } else {
        let scaled_w = (max_size * (wf / hf)).round().max(35.0);
        (Length::Fixed(scaled_w), Length::Fixed(max_size))
    }
}

/// Calculates the exact fitted width and height for an expanded image, constraining
/// both to available width and available height while maintaining exact aspect ratio.
pub fn calculate_expanded_image_size(
    orig_w: Option<u32>,
    orig_h: Option<u32>,
    max_w: f32,
    max_h: f32,
) -> (Length, Length) {
    let (w, h) = match (orig_w, orig_h) {
        (Some(w), Some(h)) if w > 0 && h > 0 => (w as f32, h as f32),
        _ => return (Length::Shrink, Length::Fixed(max_h.max(100.0))),
    };

    let scale_w = (max_w / w).max(0.0);
    let scale_h = (max_h / h).max(0.0);
    let scale = scale_w.min(scale_h).min(1.0);

    let final_w = (w * scale).round().max(1.0);
    let final_h = (h * scale).round().max(1.0);

    (Length::Fixed(final_w), Length::Fixed(final_h))
}
