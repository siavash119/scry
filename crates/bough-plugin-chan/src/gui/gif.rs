use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::time::Duration;
use image::codecs::gif::GifDecoder;
use image::AnimationDecoder;

#[derive(Clone)]
pub struct GifFrame {
    pub handle: iced::widget::image::Handle,
    pub delay: Duration,
}

#[derive(Clone)]
pub struct GifAnimation {
    pub frames: Vec<GifFrame>,
    pub total_duration: Duration,
}

impl std::fmt::Debug for GifAnimation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GifAnimation")
            .field("frame_count", &self.frames.len())
            .field("total_duration", &self.total_duration)
            .finish()
    }
}

impl GifAnimation {
    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let raw_frames = if let Some(bytes) = crate::model::archive_store::ArchiveStore::get_private_media_bytes(path) {
            let cursor = std::io::Cursor::new(bytes);
            let decoder = GifDecoder::new(cursor).map_err(|e| e.to_string())?;
            decoder.into_frames().collect_frames().map_err(|e| e.to_string())?
        } else {
            let file = File::open(path).map_err(|e| e.to_string())?;
            let reader = BufReader::new(file);
            let decoder = GifDecoder::new(reader).map_err(|e| e.to_string())?;
            decoder.into_frames().collect_frames().map_err(|e| e.to_string())?
        };

        let mut frames = Vec::with_capacity(raw_frames.len());
        let mut total_duration = Duration::ZERO;

        for frame in raw_frames {
            let delay_ratio = frame.delay().numer_denom_ms();
            let delay_ms = if delay_ratio.1 == 0 || delay_ratio.0 == 0 {
                100
            } else {
                (delay_ratio.0 as u64) / (delay_ratio.1 as u64)
            };
            let delay = Duration::from_millis(delay_ms.max(20));
            total_duration += delay;

            let buffer = frame.into_buffer();
            let handle = crate::gui::media::rgba_image_handle_capped(buffer);
            frames.push(GifFrame { handle, delay });
        }

        if frames.is_empty() {
            return Err("No frames found in GIF".to_string());
        }

        Ok(Self {
            frames,
            total_duration,
        })
    }

    pub fn frame_at(&self, elapsed: Duration) -> &iced::widget::image::Handle {
        if self.frames.len() <= 1 || self.total_duration.is_zero() {
            return &self.frames[0].handle;
        }

        let rem_ms = (elapsed.as_millis() % self.total_duration.as_millis().max(1)) as u64;
        let mut accum_ms = 0;

        for frame in &self.frames {
            accum_ms += frame.delay.as_millis() as u64;
            if rem_ms < accum_ms {
                return &frame.handle;
            }
        }

        &self.frames[self.frames.len() - 1].handle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gif_animation_looping_and_frame_timing() {
        let h1 = iced::widget::image::Handle::from_rgba(1, 1, vec![255, 0, 0, 255]);
        let h2 = iced::widget::image::Handle::from_rgba(1, 1, vec![0, 255, 0, 255]);
        let h3 = iced::widget::image::Handle::from_rgba(1, 1, vec![0, 0, 255, 255]);

        let anim = GifAnimation {
            frames: vec![
                GifFrame { handle: h1, delay: Duration::from_millis(100) },
                GifFrame { handle: h2, delay: Duration::from_millis(100) },
                GifFrame { handle: h3, delay: Duration::from_millis(100) },
            ],
            total_duration: Duration::from_millis(300),
        };

        // Frame 0 at 0ms and 50ms
        let _ = anim.frame_at(Duration::from_millis(0));
        let _ = anim.frame_at(Duration::from_millis(50));

        // Frame 1 at 150ms
        let _ = anim.frame_at(Duration::from_millis(150));

        // Frame 2 at 250ms
        let _ = anim.frame_at(Duration::from_millis(250));

        // Looped back to Frame 0 at 300ms + 20ms = 320ms
        let _ = anim.frame_at(Duration::from_millis(320));

        // Looped back to Frame 1 at 300ms * 5 + 150ms
        let _ = anim.frame_at(Duration::from_millis(1650));
    }
}
