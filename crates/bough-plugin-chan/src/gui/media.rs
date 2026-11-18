pub use bough_iced::media::{
    AspectFittedImage, MAX_SYNC_RGBA_PIXELS, compute_aspect_fitted_size,
    fallback_transparent_handle, handle_pixel_dimensions, load_image_handle_from_bytes,
    load_image_handle_from_path, resolve_effective_intrinsic_size, try_load_image_handle_from_path,
};
use iced::Length;

pub type ExpandedImage<'a, Message> = bough_iced::media::AspectFittedImage<'a, Message>;

/// Converts an [`image::RgbaImage`] into an [`iced::widget::image::Handle::Rgba`] capped below
/// `iced_wgpu`'s `MAX_SYNC_SIZE` (`2 MiB`) via [`bough_iced::media::rgba_image_handle_capped`].
pub fn rgba_image_handle_capped(img: image::RgbaImage) -> iced::widget::image::Handle {
    bough_iced::media::rgba_image_handle_capped(img.width(), img.height(), img.into_raw())
}

/// Computes the exact pixel `(width, height)` for a post thumbnail constrained to `max_size`.
pub fn compute_thumbnail_pixel_dims(
    tn_w: Option<u32>,
    tn_h: Option<u32>,
    orig_w: Option<u32>,
    orig_h: Option<u32>,
    max_size: f32,
) -> (f32, f32) {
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
        (max_size, scaled_h)
    } else {
        let scaled_w = (max_size * (wf / hf)).round().max(35.0);
        (scaled_w, max_size)
    }
}

/// Calculates the display dimensions for a post thumbnail constrained to `max_size`.
pub fn calculate_thumbnail_size(
    tn_w: Option<u32>,
    tn_h: Option<u32>,
    orig_w: Option<u32>,
    orig_h: Option<u32>,
    max_size: f32,
) -> (Length, Length) {
    let (w, h) = compute_thumbnail_pixel_dims(tn_w, tn_h, orig_w, orig_h, max_size);
    (Length::Fixed(w), Length::Fixed(h))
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
                assert!(u64::from(width) * u64::from(height) <= u64::from(MAX_SYNC_RGBA_PIXELS));
                assert!(pixels.len() < 2 * 1024 * 1024);
            }
            other => panic!("Expected Handle::Rgba, got {:?}", other),
        }
    }

    #[test]
    fn test_aspect_fitted_size_and_intrinsic_resolution() {
        let (iw, ih) = resolve_effective_intrinsic_size(
            Some(iced::Size::new(954, 536)),
            Some((1920, 1080)),
            false,
        );
        let fitted = compute_aspect_fitted_size(iw, ih, 584.0, Some(1200.0));
        assert_eq!(fitted, iced::Size::new(584.0, 329.0));

        let (sw, sh) = resolve_effective_intrinsic_size(
            Some(iced::Size::new(100, 100)),
            Some((600, 1800)),
            true,
        );
        let fitted_spoiler = compute_aspect_fitted_size(sw, sh, 584.0, Some(1200.0));
        assert_eq!(fitted_spoiler, iced::Size::new(100.0, 100.0));
    }
}
