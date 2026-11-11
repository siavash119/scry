use std::path::{Path, PathBuf};
use iced::Length;
use crate::model::api::client::{
    board_index_thumbnails_dir, find_thread_archive_dir, spawn_background_media_download,
    thread_archive_dir, year_month_from_timestamp,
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
    let thread_dir = find_thread_archive_dir(storage_dir, &clean_board, thread_no)
        .unwrap_or_else(|| thread_archive_dir(storage_dir, &clean_board, post.time, thread_no));
    let thumb_dir = thread_dir.join("thumbnails");
    let jpg_thumb = thumb_dir.join(format!("{}s.jpg", tim));
    let png_thumb = thumb_dir.join(format!("{}s.png", tim));
    let legacy_thumb = thread_dir.join(format!("{}s.jpg", tim));
    let ym = year_month_from_timestamp(post.time);
    let board_thumb = board_index_thumbnails_dir(storage_dir, &clean_board, &ym).join(format!("{}s.jpg", tim));

    if jpg_thumb.exists() && jpg_thumb.metadata().map(|m| m.len() > 64).unwrap_or(false) {
        Some(jpg_thumb)
    } else if png_thumb.exists() && png_thumb.metadata().map(|m| m.len() > 64).unwrap_or(false) {
        Some(png_thumb)
    } else if legacy_thumb.exists() && legacy_thumb.metadata().map(|m| m.len() > 64).unwrap_or(false) {
        Some(legacy_thumb)
    } else if board_thumb.exists() && board_thumb.metadata().map(|m| m.len() > 64).unwrap_or(false) {
        Some(board_thumb)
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
    let thread_dir = find_thread_archive_dir(storage_dir, &clean_board, thread_no)
        .unwrap_or_else(|| thread_archive_dir(storage_dir, &clean_board, post.time, thread_no));
    let target = thread_dir.join(&fname);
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
    let thread_dir = find_thread_archive_dir(storage_dir, &clean_board, thread_no)
        .unwrap_or_else(|| thread_archive_dir(storage_dir, &clean_board, post.time, thread_no));
    let target = thread_dir.join(&fname);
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

/// Calculates the display dimensions for a post thumbnail constrained to max_size.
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
/// This prevents empty vertical letterbox padding when an ultrawide or tall image expands.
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

