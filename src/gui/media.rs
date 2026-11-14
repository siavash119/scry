use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};
use iced::Length;

use crate::model::api::client::spawn_background_media_download;
use crate::model::api::endpoint::ChanSite;
use crate::model::api::post::Post;
use crate::model::archive_store::ArchiveStore;

/// Maximum RGBA pixel count (`width * height`) that fits strictly below `iced_wgpu`'s
/// `MAX_SYNC_SIZE` (`2 * 1024 * 1024` bytes = `524_288` RGBA pixels).
///
/// Keeping all `iced::widget::image::Handle`s as `Handle::Rgba` under this threshold guarantees
/// synchronous main-thread texture uploads and prevents `iced_wgpu`'s background `image-worker`
/// thread from calling `Queue::submit` concurrently with `Surface::configure` during window resize
/// (which otherwise triggers `wgpu`'s `ConfigureSurfaceError::GpuWaitTimeout` panic).
pub const MAX_SYNC_RGBA_PIXELS: usize = 512_000;

const MAX_CACHED_IMAGE_HANDLES: usize = 2048;

fn image_handle_cache() -> &'static RwLock<HashMap<PathBuf, iced::widget::image::Handle>> {
    static CACHE: OnceLock<RwLock<HashMap<PathBuf, iced::widget::image::Handle>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn fallback_transparent_handle() -> iced::widget::image::Handle {
    static FALLBACK: OnceLock<iced::widget::image::Handle> = OnceLock::new();
    FALLBACK
        .get_or_init(|| iced::widget::image::Handle::from_rgba(1, 1, vec![0, 0, 0, 0]))
        .clone()
}

/// Converts an [`image::RgbaImage`] into an [`iced::widget::image::Handle::Rgba`] whose byte size
/// is strictly below `iced_wgpu`'s `MAX_SYNC_SIZE` (`2 MiB`) so uploads never race with `Surface::configure`.
pub fn rgba_image_handle_capped(mut rgba: image::RgbaImage) -> iced::widget::image::Handle {
    let w = rgba.width().max(1);
    let h = rgba.height().max(1);
    let pixels = (w as usize).saturating_mul(h as usize);
    if pixels > MAX_SYNC_RGBA_PIXELS {
        let scale = (MAX_SYNC_RGBA_PIXELS as f64 / pixels as f64).sqrt();
        let new_w = ((w as f64 * scale).floor() as u32).max(1);
        let new_h = ((h as f64 * scale).floor() as u32).max(1);
        rgba = image::imageops::resize(&rgba, new_w, new_h, image::imageops::FilterType::Triangle);
    }
    iced::widget::image::Handle::from_rgba(rgba.width(), rgba.height(), rgba.into_raw())
}

/// Decodes an image file on disk into a cached [`iced::widget::image::Handle::Rgba`] capped below
/// `MAX_SYNC_SIZE` so `iced_wgpu` never dispatches background `Queue::submit` calls across threads.
pub fn cached_image_handle(path: impl AsRef<Path>) -> iced::widget::image::Handle {
    let path_ref = path.as_ref();
    if let Ok(guard) = image_handle_cache().read()
        && let Some(existing) = guard.get(path_ref)
    {
        return existing.clone();
    }

    let dyn_img = if let Some(bytes) = ArchiveStore::get_private_media_bytes(path_ref) {
        let Ok(img) = image::load_from_memory(&bytes) else {
            return fallback_transparent_handle();
        };
        img
    } else {
        let Ok(img) = image::open(path_ref) else {
            return fallback_transparent_handle();
        };
        img
    };
    let handle = rgba_image_handle_capped(dyn_img.into_rgba8());
    if let Ok(mut guard) = image_handle_cache().write() {
        if guard.len() >= MAX_CACHED_IMAGE_HANDLES {
            guard.clear();
        }
        guard.insert(path_ref.to_path_buf(), handle.clone());
    }
    handle
}

/// Clears all ephemeral private media bytes and their decoded image handles from memory.
pub fn clear_private_media_cache() {
    ArchiveStore::clear_private_media();
    if let Ok(mut guard) = image_handle_cache().write() {
        guard.retain(|p, _| !ArchiveStore::is_private_path(p));
    }
}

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
    let primary_thumb = store.thread_thumbnail_save_path(&clean_board, thread_no, post);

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
    let fname = format!("{}s.jpg", tim);
    let candidate = store.board_thumbnail_save_path(&clean_board, op);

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rgba_image_handle_capped_stays_below_iced_wgpu_sync_limit() {
        let large = image::RgbaImage::from_pixel(1920, 1080, image::Rgba([10, 20, 30, 255]));
        let handle = rgba_image_handle_capped(large);
        match handle {
            iced::advanced::image::Handle::Rgba {
                width,
                height,
                pixels,
                ..
            } => {
                assert!((width as usize) * (height as usize) <= MAX_SYNC_RGBA_PIXELS);
                assert!(pixels.len() < 2 * 1024 * 1024);
            }
            other => panic!("Expected Handle::Rgba, got {:?}", other),
        }
    }
}
