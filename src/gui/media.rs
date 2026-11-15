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

pub(crate) fn fallback_transparent_handle() -> iced::widget::image::Handle {
    static FALLBACK: OnceLock<iced::widget::image::Handle> = OnceLock::new();
    FALLBACK
        .get_or_init(|| iced::widget::image::Handle::from_rgba(1, 1, vec![0, 0, 0, 0]))
        .clone()
}

/// Extracts `(width, height)` in O(1) from a decoded RGBA [`iced::widget::image::Handle`],
/// ignoring the `1x1` transparent fallback placeholder.
pub fn handle_pixel_dimensions(handle: &iced::widget::image::Handle) -> Option<(u32, u32)> {
    match handle {
        iced::widget::image::Handle::Rgba { width, height, .. } if *width > 1 || *height > 1 => {
            Some((*width, *height))
        }
        _ => None,
    }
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

/// Computes the exact fitted `(width, height)` for an expanded image given its actual decoded
/// texture dimensions `tex_size`, optional post metadata `natural_size`, whether the handle is a
/// temporary thumbnail fallback while downloading, and the effective `(max_w, max_h)` limits.
pub fn compute_aspect_fitted_size(
    tex_size: Option<iced::Size<u32>>,
    natural_size: Option<(u32, u32)>,
    is_thumbnail_fallback: bool,
    max_w: f32,
    max_h: f32,
) -> iced::Size {
    let eff_max_w = max_w.max(1.0);
    let eff_max_h = max_h.max(1.0);

    let (nat_w, nat_h) = match tex_size {
        Some(ts) if ts.width > 1 || ts.height > 1 => {
            let tex_w = ts.width.max(1) as f32;
            let tex_h = ts.height.max(1) as f32;
            let tex_ar = tex_w / tex_h;
            if let Some((ow, oh)) = natural_size.filter(|&(w, h)| w > 0 && h > 0) {
                let orig_ar = ow as f32 / oh as f32;
                let rel_ar_diff = (orig_ar - tex_ar).abs() / tex_ar.max(0.001);
                if is_thumbnail_fallback && rel_ar_diff > 0.10 {
                    // Spoiler or non-matching placeholder thumbnail while full image downloads
                    (tex_w, tex_h)
                } else if rel_ar_diff <= 0.05 {
                    (ow as f32, oh as f32)
                } else {
                    (ow as f32, (ow as f32) / tex_ar)
                }
            } else {
                (tex_w, tex_h)
            }
        }
        _ => natural_size
            .filter(|&(w, h)| w > 0 && h > 0)
            .map(|(w, h)| (w as f32, h as f32))
            .unwrap_or((100.0, 100.0)),
    };

    let scale = (eff_max_w / nat_w)
        .min(eff_max_h / nat_h)
        .clamp(0.0, 1.0);

    iced::Size::new(
        (nat_w * scale).round().max(1.0),
        (nat_h * scale).round().max(1.0),
    )
}

/// Inline-expanded image widget that resolves both width and height dynamically during layout
/// from the parent's actual `limits` and the decoded texture's aspect ratio, preventing any
/// vertical or horizontal letterboxing / blank space above or below expanded images.
pub struct ExpandedImage {
    handle: iced::widget::image::Handle,
    natural_size: Option<(u32, u32)>,
    is_thumbnail_fallback: bool,
    max_width: f32,
    max_height: f32,
}

impl ExpandedImage {
    pub fn new(
        handle: iced::widget::image::Handle,
        natural_size: Option<(u32, u32)>,
        is_thumbnail_fallback: bool,
        max_width: f32,
        max_height: f32,
    ) -> Self {
        Self {
            handle,
            natural_size,
            is_thumbnail_fallback,
            max_width,
            max_height,
        }
    }
}

impl iced::advanced::widget::Meta for ExpandedImage {}

impl<Message, Theme, Renderer> iced::advanced::Widget<Message, Theme, Renderer> for ExpandedImage
where
    Renderer: iced::advanced::image::Renderer<Handle = iced::widget::image::Handle>,
{
    fn size(&self) -> iced::Size<Length> {
        iced::Size {
            width: Length::Fit,
            height: Length::Fit,
        }
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &Renderer,
        limits: &iced::advanced::layout::Limits,
    ) {
        let tex_size = renderer.measure_image(&self.handle);
        let eff_max_w = if limits.infinite.width {
            self.max_width
        } else {
            self.max_width.min(limits.max.width)
        }
        .max(1.0);
        let eff_max_h = if limits.infinite.height {
            self.max_height
        } else {
            self.max_height.min(limits.max.height)
        }
        .max(1.0);
        let fitted = compute_aspect_fitted_size(
            tex_size,
            self.natural_size,
            self.is_thumbnail_fallback,
            eff_max_w,
            eff_max_h,
        );
        tree.size = limits.resolve(
            Length::Fixed(fitted.width),
            Length::Fixed(fitted.height),
            fitted,
        );
    }

    fn draw(
        &self,
        _tree: &iced::advanced::widget::Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout,
        _cursor: iced::advanced::mouse::Cursor,
        _viewport: &iced::Rectangle,
    ) {
        iced::widget::image::draw(
            renderer,
            layout,
            &self.handle,
            None,
            iced::border::Radius::default(),
            iced::ContentFit::Fill,
            iced::widget::image::FilterMethod::Linear,
            iced::Rotation::default(),
            1.0,
            1.0,
        );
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

    #[test]
    fn test_compute_aspect_fitted_size_zero_letterboxing_across_constraints() {
        // 1. Capped RGBA handle (954x536) for 1920x1080 image constrained to 584px width, 1200px height
        let fitted = compute_aspect_fitted_size(
            Some(iced::Size::new(954, 536)),
            Some((1920, 1080)),
            false,
            584.0,
            1200.0,
        );
        assert_eq!(fitted, iced::Size::new(584.0, 329.0));

        // 2. Tall portrait image (1080x1920) constrained by narrow 384px width even when max_h is 1260px
        let fitted_tall = compute_aspect_fitted_size(
            Some(iced::Size::new(536, 954)),
            Some((1080, 1920)),
            false,
            384.0,
            1260.0,
        );
        assert_eq!(fitted_tall, iced::Size::new(384.0, 683.0));

        // 3. Spoiler placeholder thumbnail (100x100) while 600x1800 portrait image is still downloading
        let fitted_spoiler = compute_aspect_fitted_size(
            Some(iced::Size::new(100, 100)),
            Some((600, 1800)),
            true,
            584.0,
            1200.0,
        );
        assert_eq!(fitted_spoiler, iced::Size::new(100.0, 100.0));

        // 4. Legacy archive image with missing post dimensions (`None`) uses actual texture size
        let fitted_legacy = compute_aspect_fitted_size(
            Some(iced::Size::new(800, 400)),
            None,
            false,
            600.0,
            1000.0,
        );
        assert_eq!(fitted_legacy, iced::Size::new(600.0, 300.0));
    }
}
