//! Toolkit-independent `MediaStore`, `"scry-media-worker"` background RGBA/tile/GIF-ring decoder,
//! zero-copy `Arc<[u8]>` pixel and ephemeral buffers, byte-weighted `MediaResidencyPolicy` working-set
//! eviction, `(TabId, EphemeralMediaRole)` scope tracking, and `MediaCacheEpoch` private invalidation.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::{BufReader, Cursor};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};

use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder, ImageDecoder};
use scry_core::{
    EphemeralMediaRole, MediaKey, MediaPinScope, MediaResidencyConfig, MediaResidencyPolicy, TabId,
};

/// Maximum RGBA pixel count (`width * height` = `512_000` RGBA pixels, `< 2 MiB`) so synchronous
/// preview and tile texture uploads stay bounded without blocking window resize passes.
pub const MAX_SYNC_RGBA_PIXELS: u32 = 512_000;

/// Maximum pixel width (`2048`px) per [`RgbaTile`] so every tile fits inside a standard `2048x2048`
/// GPU texture-atlas page without driver slicing.
pub const MAX_ATLAS_TILE_WIDTH: u32 = 2048;

/// Bounded frame lookahead capacity per active expanded animated GIF stream (`<= 8 MiB` total).
pub const STREAMING_GIF_RING_FRAMES: usize = 4;

/// Default maximum image width (in pixels) accepted by bounded decoders.
pub const MAX_DECODE_IMAGE_DIM: u32 = 16_384;

/// Default maximum image height (in pixels) accepted by bounded decoders so tall vertical
/// infographics/webcomics (e.g. `800×20_000`) decode cleanly while pixel bombs remain blocked
/// by [`MAX_DECODE_ALLOC_BYTES`].
pub const MAX_DECODE_IMAGE_HEIGHT: u32 = 32_768;

/// Default maximum allocation budget (in bytes) accepted by bounded decoders.
pub const MAX_DECODE_ALLOC_BYTES: u64 = 128 * 1024 * 1024;

/// Maximum CAPTCHA image width/height (in pixels).
pub const MAX_CAPTCHA_IMAGE_DIM: u32 = 2048;

/// Maximum CAPTCHA image allocation budget (in bytes).
pub const MAX_CAPTCHA_ALLOC_BYTES: u64 = 16 * 1024 * 1024;

/// Maximum canvas width/height (in pixels) accepted for animated GIF decoding.
pub const MAX_GIF_CANVAS_DIM: u32 = 4096;

/// Maximum number of frames decoded into an in-memory [`GifAnimation`].
pub const MAX_GIF_FRAMES: usize = 512;

/// Maximum total decoded RGBA bytes across all frames of an in-memory [`GifAnimation`].
pub const MAX_GIF_TOTAL_DECODED_BYTES: usize = 64 * 1024 * 1024;

/// Constructs strict [`image::Limits`] capping both width/height and decoded allocation bytes
/// to prevent decompression / pixel-bomb OOMs on untrusted media.
pub fn strict_image_limits(max_dim: u32, max_alloc_bytes: u64) -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(max_dim);
    limits.max_image_height = Some(if max_dim == MAX_DECODE_IMAGE_DIM {
        MAX_DECODE_IMAGE_HEIGHT
    } else {
        max_dim
    });
    limits.max_alloc = Some(max_alloc_bytes);
    limits
}

/// Decodes encoded image bytes in memory with strict dimension and allocation limits.
pub fn decode_image_with_limits(
    bytes: &[u8],
    max_dim: u32,
    max_alloc_bytes: u64,
) -> Result<image::DynamicImage, String> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    reader.limits(strict_image_limits(max_dim, max_alloc_bytes));
    reader.decode().map_err(|e| e.to_string())
}

/// Decodes an image file on disk by sniffing magic bytes with strict dimension and allocation limits.
pub fn decode_image_from_path_with_limits(
    path: &Path,
    max_dim: u32,
    max_alloc_bytes: u64,
) -> Result<image::DynamicImage, String> {
    let mut reader = image::ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    reader.limits(strict_image_limits(max_dim, max_alloc_bytes));
    reader.decode().map_err(|e| e.to_string())
}

const MAX_DIMENSION_CACHE_ENTRIES: usize = 4096;
/// Intra-pass coalescing cap (matching 4-tile `CardMediaGrid` bursts); `trim_transient_sources_after_frame`
/// trims `transient_sources` down to at most `1` active resize source at the end of every surface pass.
const MAX_INTRA_FRAME_DECODE_COALESCE: usize = 4;
const MAX_ACTIVE_RESIZE_SOURCE_BYTES: usize = 64 * 1024 * 1024;
const WORKER_SCRATCH_RETAIN_CAP_BYTES: usize = 8 * 1024 * 1024;
const RESIZE_SETTLE_DEBOUNCE: Duration = Duration::from_millis(35);

type PrivateBytesMap = HashMap<String, Arc<[u8]>>;
type TiledRenderKey = (MediaKey, u32, u32);
type PendingGpuDecodeList = Vec<(MediaKey, MediaCacheEpoch, Arc<image::RgbaImage>)>;

/// Thread-safe shared map of zero-copy in-memory media byte slices for private and unpinned tabs.
pub type SharedPrivateBytes = Arc<RwLock<PrivateBytesMap>>;

fn vec_into_shared_slice(mut v: Vec<u8>) -> Arc<[u8]> {
    v.shrink_to_fit();
    Arc::from(v.into_boxed_slice())
}

/// Captures a detached point-in-time snapshot of `src` by cloning only the `String -> Arc<[u8]>`
/// map handles when non-empty, so background offscreen screenshot workers never contend with or
/// race a concurrent `clear_private()` on the UI thread.
pub fn snapshot_shared_private_bytes(src: &SharedPrivateBytes) -> SharedPrivateBytes {
    let map = match src.read() {
        Ok(guard) if !guard.is_empty() => guard.clone(),
        _ => HashMap::new(),
    };
    Arc::new(RwLock::new(map))
}

/// Observable residency and byte-accounting snapshot at the [`MediaStore`] interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaResidencyStats {
    pub preview_count: usize,
    pub preview_bytes: usize,
    pub pinned_full_res_count: usize,
    pub warm_unpinned_count: usize,
    pub warm_unpinned_bytes: usize,
    pub total_full_res_bytes: usize,
    pub tiled_render_count: usize,
    pub transient_source_count: usize,
    pub streaming_gif_count: usize,
    pub streaming_gif_frames_buffered: usize,
    pub ephemeral_entry_count: usize,
    pub ephemeral_bytes: usize,
}

/// Decoded zero-copy RGBA8 pixel buffer (`width * height * 4` bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedRgbaBuffer {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}

/// Single synchronous sub-`512k` (`<= 2048`px wide) physical-pixel RGBA tile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaTile {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}

/// Physical-pixel resampled image partitioned into seamless edge-to-edge [`RgbaTile`]s.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TiledRgbaImage {
    pub physical_width: u32,
    pub physical_height: u32,
    pub tiles: Vec<RgbaTile>,
}

impl TiledRgbaImage {
    pub fn byte_len(&self) -> usize {
        self.tiles
            .iter()
            .fold(0usize, |acc, t| acc.saturating_add(t.rgba.len()))
    }
}

/// Slices `img` into seamless edge-to-edge [`RgbaTile`]s each bounded by [`MAX_ATLAS_TILE_WIDTH`]
/// and [`MAX_SYNC_RGBA_PIXELS`].
pub fn slice_rgba_into_sync_tiles(img: &image::RgbaImage) -> TiledRgbaImage {
    let phys_w = img.width().max(1);
    let phys_h = img.height().max(1);
    if phys_w <= MAX_ATLAS_TILE_WIDTH
        && u64::from(phys_w).saturating_mul(u64::from(phys_h)) <= u64::from(MAX_SYNC_RGBA_PIXELS)
    {
        return TiledRgbaImage {
            physical_width: phys_w,
            physical_height: phys_h,
            tiles: vec![RgbaTile {
                x: 0,
                y: 0,
                width: phys_w,
                height: phys_h,
                rgba: Arc::from(img.as_raw().as_slice()),
            }],
        };
    }

    let mut tiles = Vec::new();
    let mut x = 0u32;
    while x < phys_w {
        let col_w = (phys_w - x).clamp(1, MAX_ATLAS_TILE_WIDTH);
        let max_row_h = (MAX_SYNC_RGBA_PIXELS / col_w).max(1);
        let mut y = 0u32;
        while y < phys_h {
            let row_h = (phys_h - y).clamp(1, max_row_h);
            let sub = image::imageops::crop_imm(img, x, y, col_w, row_h).to_image();
            tiles.push(RgbaTile {
                x,
                y,
                width: col_w,
                height: row_h,
                rgba: vec_into_shared_slice(sub.into_raw()),
            });
            y = y.saturating_add(row_h);
        }
        x = x.saturating_add(col_w);
    }

    TiledRgbaImage {
        physical_width: phys_w,
        physical_height: phys_h,
        tiles,
    }
}

/// Caps raw `width * height * 4` RGBA bytes at [`MAX_SYNC_RGBA_PIXELS`], downsampling proportionally
/// with `FilterType::Triangle` when needed and returning `None` on invalid dimensions/buffer length.
pub fn cap_rgba_buffer(width: u32, height: u32, mut rgba: Vec<u8>) -> Option<DecodedRgbaBuffer> {
    if width == 0 || height == 0 {
        return None;
    }
    let expected_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))?;
    if rgba.len() < expected_len {
        return None;
    }
    if rgba.len() > expected_len {
        rgba.truncate(expected_len);
    }

    let total_pixels = u64::from(width).saturating_mul(u64::from(height));
    if total_pixels <= u64::from(MAX_SYNC_RGBA_PIXELS) {
        return Some(DecodedRgbaBuffer {
            width,
            height,
            rgba: vec_into_shared_slice(rgba),
        });
    }

    let img = image::RgbaImage::from_raw(width, height, rgba)?;
    let scale = (f64::from(MAX_SYNC_RGBA_PIXELS) / (total_pixels as f64)).sqrt();
    let mut new_w = ((f64::from(width) * scale).floor() as u32).max(1);
    let mut new_h = ((f64::from(height) * scale).floor() as u32).max(1);
    if u64::from(new_w) * u64::from(new_h) > u64::from(MAX_SYNC_RGBA_PIXELS) {
        if new_w >= new_h {
            new_w = (MAX_SYNC_RGBA_PIXELS / new_h).max(1);
        } else {
            new_h = (MAX_SYNC_RGBA_PIXELS / new_w).max(1);
        }
    }
    let resized =
        image::imageops::resize(&img, new_w, new_h, image::imageops::FilterType::Triangle);
    Some(DecodedRgbaBuffer {
        width: resized.width(),
        height: resized.height(),
        rgba: vec_into_shared_slice(resized.into_raw()),
    })
}

/// Canonical width/height (in cells) of the downsampled sensitive-media blur grid shared across
/// `scry-iced`, `scry-egui`, and offscreen screenshots.
pub const SENSITIVE_BLUR_DIM: u32 = 16;

/// Downsamples `buf` into a `cols × rows` RGBA box-averaged blur grid blended 50/50 against
/// `bg_surface_rgb`. Returns an empty `Vec` if `buf.rgba` is truncated or `cols`/`rows` is `0`.
fn blur_rgba_box_grid(
    buf: &DecodedRgbaBuffer,
    cols: u32,
    rows: u32,
    bg_surface_rgb: [u8; 3],
) -> Vec<u8> {
    if cols == 0 || rows == 0 {
        return Vec::new();
    }
    let sw = buf.width.max(1);
    let sh = buf.height.max(1);
    let src = buf.rgba.as_ref();
    let expected = (sw as usize).saturating_mul(sh as usize).saturating_mul(4);
    if src.len() < expected {
        return Vec::new();
    }
    let [sr, sg, sb] = bg_surface_rgb;
    let out_len = (cols as usize)
        .saturating_mul(rows as usize)
        .saturating_mul(4);
    let mut out = vec![0u8; out_len];
    for by in 0..rows {
        let y0 = (by.saturating_mul(sh) / rows).min(sh.saturating_sub(1));
        let y1 = ((by.saturating_add(1).saturating_mul(sh) / rows).max(y0.saturating_add(1)))
            .min(sh);
        for bx in 0..cols {
            let x0 = (bx.saturating_mul(sw) / cols).min(sw.saturating_sub(1));
            let x1 = ((bx.saturating_add(1).saturating_mul(sw) / cols).max(x0.saturating_add(1)))
                .min(sw);
            let step_x = (x1.saturating_sub(x0) / 4).max(1);
            let step_y = (y1.saturating_sub(y0) / 4).max(1);
            let mut r_acc = 0u32;
            let mut g_acc = 0u32;
            let mut b_acc = 0u32;
            let mut count = 0u32;
            let mut sy = y0;
            while sy < y1 {
                let mut sx = x0;
                while sx < x1 {
                    let idx = (sy as usize)
                        .saturating_mul(sw as usize)
                        .saturating_add(sx as usize)
                        .saturating_mul(4);
                    if let Some(px) = src.get(idx..idx.saturating_add(4)) {
                        r_acc = r_acc.saturating_add(u32::from(px[0]));
                        g_acc = g_acc.saturating_add(u32::from(px[1]));
                        b_acc = b_acc.saturating_add(u32::from(px[2]));
                        count = count.saturating_add(1);
                    }
                    sx = sx.saturating_add(step_x);
                }
                sy = sy.saturating_add(step_y);
            }
            let denom = count.max(1);
            let dst = (by.saturating_mul(cols).saturating_add(bx) as usize).saturating_mul(4);
            if let Some(dst_px) = out.get_mut(dst..dst.saturating_add(4)) {
                dst_px[0] = (((r_acc / denom) as u8) / 2).saturating_add(sr / 2);
                dst_px[1] = (((g_acc / denom) as u8) / 2).saturating_add(sg / 2);
                dst_px[2] = (((b_acc / denom) as u8) / 2).saturating_add(sb / 2);
                dst_px[3] = 255;
            }
        }
    }
    out
}

/// Downsamples `buf` into the canonical `16×16` RGBA box-blurred buffer blended 50/50 against
/// `bg_surface_rgb`.
pub fn blur_rgba_box(buf: &DecodedRgbaBuffer, bg_surface_rgb: [u8; 3]) -> Vec<u8> {
    blur_rgba_box_grid(buf, SENSITIVE_BLUR_DIM, SENSITIVE_BLUR_DIM, bg_surface_rgb)
}

/// Decodes encoded image bytes (`PNG`, `JPEG`, `GIF`, `WebP`) in memory into a capped [`DecodedRgbaBuffer`].
pub fn load_capped_rgba_from_bytes(bytes: &[u8]) -> Option<DecodedRgbaBuffer> {
    let dyn_img =
        decode_image_with_limits(bytes, MAX_DECODE_IMAGE_DIM, MAX_DECODE_ALLOC_BYTES).ok()?;
    let rgba = dyn_img.into_rgba8();
    cap_rgba_buffer(rgba.width(), rgba.height(), rgba.into_raw())
}

/// Decodes an image file on disk by sniffing its magic bytes (`with_guessed_format`) rather than
/// trusting the filename extension — handles CDN responses such as Reddit's `?auto=webp` saved
/// under a `.jpeg` extension.
fn decode_dynamic_image_from_path(path: &Path) -> Option<image::DynamicImage> {
    decode_image_from_path_with_limits(path, MAX_DECODE_IMAGE_DIM, MAX_DECODE_ALLOC_BYTES).ok()
}

/// Decodes an image file on disk into a size-capped [`DecodedRgbaBuffer`].
pub fn try_load_capped_rgba_from_path(path: &Path) -> Option<DecodedRgbaBuffer> {
    let dyn_img = decode_dynamic_image_from_path(path)?;
    let rgba = dyn_img.into_rgba8();
    cap_rgba_buffer(rgba.width(), rgba.height(), rgba.into_raw())
}

fn decode_gif_frame(frame: image::Frame) -> GifFrameRgba {
    let delay_ratio = frame.delay().numer_denom_ms();
    let delay_ms = if delay_ratio.1 == 0 || delay_ratio.0 == 0 {
        100
    } else {
        u64::from(delay_ratio.0) / u64::from(delay_ratio.1)
    };
    let delay = Duration::from_millis(delay_ms.max(20));
    let buffer = frame.into_buffer();
    let capped = cap_rgba_buffer(buffer.width(), buffer.height(), buffer.into_raw())
        .unwrap_or_else(|| DecodedRgbaBuffer {
            width: 1,
            height: 1,
            rgba: Arc::from([0u8, 0, 0, 0].as_slice()),
        });
    GifFrameRgba {
        width: capped.width,
        height: capped.height,
        rgba: capped.rgba,
        delay,
    }
}

/// Single decoded RGBA frame of a [`GifAnimation`] or streamed GIF ring.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GifFrameRgba {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
    pub delay: Duration,
}

/// Toolkit-free decoded animated GIF sequence with pre-capped zero-copy RGBA frame buffers.
#[derive(Clone)]
pub struct GifAnimation {
    pub frames: Arc<Vec<GifFrameRgba>>,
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
    fn from_frames_iter(frames_iter: image::Frames<'_>) -> Result<Self, String> {
        let mut frames = Vec::new();
        let mut total_duration = Duration::ZERO;
        let mut total_bytes = 0usize;
        for frame_res in frames_iter {
            if frames.len() >= MAX_GIF_FRAMES {
                break;
            }
            let raw = frame_res.map_err(|e| e.to_string())?;
            let decoded = decode_gif_frame(raw);
            let next_bytes = total_bytes.saturating_add(decoded.rgba.len());
            if !frames.is_empty() && next_bytes > MAX_GIF_TOTAL_DECODED_BYTES {
                break;
            }
            total_bytes = next_bytes;
            total_duration += decoded.delay;
            frames.push(decoded);
        }
        if frames.is_empty() {
            return Err("No frames found in GIF".to_string());
        }
        Ok(Self {
            frames: Arc::new(frames),
            total_duration,
        })
    }

    fn validate_gif_canvas_dims(w: u32, h: u32) -> Result<(), String> {
        if w == 0 || h == 0 || w > MAX_GIF_CANVAS_DIM || h > MAX_GIF_CANVAS_DIM {
            return Err(format!(
                "GIF canvas dimensions {w}x{h} exceed limit {MAX_GIF_CANVAS_DIM}x{MAX_GIF_CANVAS_DIM}"
            ));
        }
        Ok(())
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let cursor = Cursor::new(bytes);
        let decoder = GifDecoder::new(cursor).map_err(|e| e.to_string())?;
        let (w, h) = decoder.dimensions();
        Self::validate_gif_canvas_dims(w, h)?;
        Self::from_frames_iter(decoder.into_frames())
    }

    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let reader = BufReader::new(file);
        let decoder = GifDecoder::new(reader).map_err(|e| e.to_string())?;
        let (w, h) = decoder.dimensions();
        Self::validate_gif_canvas_dims(w, h)?;
        Self::from_frames_iter(decoder.into_frames())
    }

    pub fn byte_len(&self) -> usize {
        self.frames
            .iter()
            .fold(0usize, |acc, f| acc.saturating_add(f.rgba.len()))
    }

    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1
    }

    pub fn frame_index_at(&self, elapsed: Duration) -> usize {
        if self.frames.len() <= 1 || self.total_duration.is_zero() {
            return 0;
        }
        let rem_ms = (elapsed.as_millis() % self.total_duration.as_millis().max(1)) as u64;
        let mut accum_ms = 0u64;
        for (idx, frame) in self.frames.iter().enumerate() {
            accum_ms += frame.delay.as_millis() as u64;
            if rem_ms < accum_ms {
                return idx;
            }
        }
        self.frames.len().saturating_sub(1)
    }

    pub fn frame_at(&self, elapsed: Duration) -> Option<&GifFrameRgba> {
        let idx = self.frame_index_at(elapsed);
        self.frames.get(idx)
    }
}

/// Maximum MP4 byte size (`25 MiB`) eligible for inline animated-GIF transcoding via `ffmpeg`.
pub const MAX_MP4_GIF_TRANSCODE_BYTES: usize = 25 * 1024 * 1024;

const FFMPEG_GIF_FILTER_GRAPH: &str = "fps=15,scale='min(640,iw)':-1:flags=lanczos,split[s0][s1];[s0]palettegen=max_colors=128:stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=3";

/// Returns whether `ffmpeg` is available on `PATH` for inline MP4-to-GIF transcoding (cached once).
pub fn is_ffmpeg_available() -> bool {
    static AVAILABLE: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        std::process::Command::new("ffmpeg")
            .arg("-version")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    });
    *AVAILABLE
}

struct TranscodeTempFileGuard(std::path::PathBuf);

impl Drop for TranscodeTempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn run_ffmpeg_mp4_pipe_to_gif(mp4_bytes: &[u8]) -> Result<Vec<u8>, String> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let mut child = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-f",
            "mp4",
            "-i",
            "pipe:0",
            "-vf",
            FFMPEG_GIF_FILTER_GRAPH,
            "-loop",
            "0",
            "-f",
            "gif",
            "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to spawn ffmpeg: {e}"))?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "Failed to open ffmpeg stdin".to_string())?;
    let input_owned = mp4_bytes.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&input_owned);
        let _ = stdin.flush();
    });

    let output = child
        .wait_with_output()
        .map_err(|e| format!("Failed waiting for ffmpeg: {e}"))?;
    let _ = writer.join();

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "ffmpeg pipe transcode failed ({}): {}",
            output.status,
            stderr.trim()
        ));
    }
    if !output.stdout.starts_with(b"GIF8") {
        return Err("ffmpeg did not emit valid GIF8 header".to_string());
    }
    Ok(output.stdout)
}

fn run_ffmpeg_mp4_file_to_gif(mp4_bytes: &[u8]) -> Result<Vec<u8>, String> {
    use std::process::{Command, Stdio};
    use std::sync::atomic::AtomicU64;

    static TMP_SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = std::env::temp_dir().join(format!(
        "scry-gif-transcode-{}-{seq}.mp4",
        std::process::id()
    ));
    let guard = TranscodeTempFileGuard(tmp_path.clone());
    crate::verified_io::write_atomic_0600(&tmp_path, mp4_bytes)
        .map_err(|e| format!("Failed to stage temp MP4 for ffmpeg: {e}"))?;

    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&guard.0)
        .args([
            "-vf",
            FFMPEG_GIF_FILTER_GRAPH,
            "-loop",
            "0",
            "-f",
            "gif",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Failed to run ffmpeg on temp MP4: {e}"))?;

    drop(guard);

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "ffmpeg file transcode failed ({}): {}",
            output.status,
            stderr.trim()
        ));
    }
    if !output.stdout.starts_with(b"GIF8") {
        return Err("ffmpeg did not emit valid GIF8 header".to_string());
    }
    Ok(output.stdout)
}

/// Transcodes a short silent looping MP4 (such as X's `animated_gif` `tweet_video/*.mp4`) into
/// animated GIF bytes for inline playback in [`MediaStore`]'s streaming GIF ring.
///
/// Attempts zero-disk-trace `pipe:0` first (honoring Private Tab isolation); only falls back to a
/// `0600` auto-removed temp file for non-faststart MP4s when `allow_temp_file_fallback` is `true`.
pub fn transcode_mp4_to_gif_bytes(
    mp4_bytes: &[u8],
    allow_temp_file_fallback: bool,
) -> Result<Vec<u8>, String> {
    if mp4_bytes.is_empty() {
        return Err("MP4 payload is empty".to_string());
    }
    if mp4_bytes.len() > MAX_MP4_GIF_TRANSCODE_BYTES {
        return Err(format!(
            "MP4 payload ({} bytes) exceeds {} byte inline GIF limit",
            mp4_bytes.len(),
            MAX_MP4_GIF_TRANSCODE_BYTES
        ));
    }
    if !is_ffmpeg_available() {
        return Err("ffmpeg is not available on PATH".to_string());
    }
    match run_ffmpeg_mp4_pipe_to_gif(mp4_bytes) {
        Ok(gif) => Ok(gif),
        Err(pipe_err) if allow_temp_file_fallback => run_ffmpeg_mp4_file_to_gif(mp4_bytes)
            .map_err(|file_err| format!("{pipe_err}; fallback: {file_err}")),
        Err(pipe_err) => Err(pipe_err),
    }
}

/// Monotonic generation token pairing `global` (incremented on `clear_private` and `clear_all`)
/// with per-key `key` (incremented on `invalidate_key` and `store_private_bytes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MediaCacheEpoch {
    pub global: u64,
    pub key: u64,
}

#[derive(Default)]
struct EpochTracker {
    global_epoch: u64,
    key_epochs: HashMap<MediaKey, u64>,
}

impl EpochTracker {
    fn snapshot(&self, key: &MediaKey) -> MediaCacheEpoch {
        MediaCacheEpoch {
            global: self.global_epoch,
            key: self.key_epochs.get(key).copied().unwrap_or(0),
        }
    }

    fn matches(&self, key: &MediaKey, expected: MediaCacheEpoch) -> bool {
        self.global_epoch == expected.global
            && self.key_epochs.get(key).copied().unwrap_or(0) == expected.key
    }

    fn bump_key(&mut self, key: &MediaKey) {
        let next = self
            .key_epochs
            .get(key)
            .copied()
            .unwrap_or(0)
            .wrapping_add(1);
        if self.key_epochs.len() >= MAX_DIMENSION_CACHE_ENTRIES
            && !self.key_epochs.contains_key(key)
        {
            self.global_epoch = self.global_epoch.wrapping_add(1);
            self.key_epochs.clear();
        }
        self.key_epochs.insert(key.clone(), next);
    }

    fn bump_global(&mut self) {
        self.global_epoch = self.global_epoch.wrapping_add(1);
    }
}

#[derive(Clone, Copy, Debug)]
struct EphemeralEntryMeta {
    tab_id: Option<TabId>,
    role: EphemeralMediaRole,
    is_private: bool,
}

#[derive(Default)]
struct EphemeralScopeRegistry {
    meta: HashMap<String, EphemeralEntryMeta>,
    by_tab: HashMap<TabId, HashSet<String>>,
}

impl EphemeralScopeRegistry {
    fn register(&mut self, ephem_key: String, meta: EphemeralEntryMeta) {
        if let Some(prev) = self.meta.insert(ephem_key.clone(), meta)
            && let Some(prev_tid) = prev.tab_id
            && Some(prev_tid) != meta.tab_id
            && let Some(set) = self.by_tab.get_mut(&prev_tid)
        {
            set.remove(&ephem_key);
            if set.is_empty() {
                self.by_tab.remove(&prev_tid);
            }
        }
        if let Some(tid) = meta.tab_id {
            self.by_tab.entry(tid).or_default().insert(ephem_key);
        }
    }

    fn remove_key(&mut self, ephem_key: &str) -> Option<EphemeralEntryMeta> {
        let removed = self.meta.remove(ephem_key)?;
        if let Some(tid) = removed.tab_id
            && let Some(set) = self.by_tab.get_mut(&tid)
        {
            set.remove(ephem_key);
            if set.is_empty() {
                self.by_tab.remove(&tid);
            }
        }
        Some(removed)
    }

    fn take_tab_keys(&mut self, tab_id: TabId) -> Vec<String> {
        let Some(keys) = self.by_tab.remove(&tab_id) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(keys.len());
        for k in keys {
            self.meta.remove(&k);
            out.push(k);
        }
        out
    }

    fn take_tab_original_keys(&mut self, tab_id: TabId) -> Vec<String> {
        let Some(set) = self.by_tab.get_mut(&tab_id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        set.retain(|k| {
            let is_orig = self
                .meta
                .get(k)
                .is_some_and(|m| m.role == EphemeralMediaRole::FullOriginal);
            if is_orig {
                self.meta.remove(k);
                out.push(k.clone());
                false
            } else {
                true
            }
        });
        if set.is_empty() {
            self.by_tab.remove(&tab_id);
        }
        out
    }

    fn take_private_keys(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        self.meta.retain(|k, m| {
            if m.is_private {
                out.push(k.clone());
                false
            } else {
                true
            }
        });
        for k in &out {
            for set in self.by_tab.values_mut() {
                set.remove(k);
            }
        }
        self.by_tab.retain(|_, s| !s.is_empty());
        out
    }

    fn retain_tabs(&mut self, keep_tabs: &HashSet<TabId>) -> Vec<String> {
        let dead_tabs: Vec<TabId> = self
            .by_tab
            .keys()
            .copied()
            .filter(|tid| !keep_tabs.contains(tid))
            .collect();
        let mut out = Vec::new();
        for tid in dead_tabs {
            if let Some(keys) = self.by_tab.remove(&tid) {
                for k in keys {
                    self.meta.remove(&k);
                    out.push(k);
                }
            }
        }
        out
    }

    fn clear_all(&mut self) {
        self.meta.clear();
        self.by_tab.clear();
    }
}

#[derive(Default)]
struct PreviewLru {
    entries: HashMap<MediaKey, (DecodedRgbaBuffer, u64)>,
    order: BTreeMap<u64, MediaKey>,
    next_seq: u64,
    total_bytes: usize,
}

impl PreviewLru {
    fn touch_seq(&mut self) -> u64 {
        self.next_seq = self.next_seq.wrapping_add(1);
        self.next_seq
    }

    fn peek_and_touch(&mut self, key: &MediaKey) -> Option<DecodedRgbaBuffer> {
        let (buf, old_seq) = self.entries.get(key)?.clone();
        self.order.remove(&old_seq);
        let seq = self.touch_seq();
        self.entries.insert(key.clone(), (buf.clone(), seq));
        self.order.insert(seq, key.clone());
        Some(buf)
    }

    fn insert(
        &mut self,
        key: MediaKey,
        buf: DecodedRgbaBuffer,
        budget_bytes: usize,
    ) -> Vec<MediaKey> {
        self.remove(&key);
        let cost = buf.rgba.len();
        let seq = self.touch_seq();
        self.total_bytes = self.total_bytes.saturating_add(cost);
        self.order.insert(seq, key.clone());
        self.entries.insert(key, (buf, seq));
        self.trim_to(budget_bytes)
    }

    fn trim_to(&mut self, budget_bytes: usize) -> Vec<MediaKey> {
        let mut evicted = Vec::new();
        while self.total_bytes > budget_bytes && self.entries.len() > 1 {
            let Some((&oldest_seq, _)) = self.order.iter().next() else {
                break;
            };
            let Some(oldest_key) = self.order.remove(&oldest_seq) else {
                break;
            };
            if let Some((old_buf, _)) = self.entries.remove(&oldest_key) {
                self.total_bytes = self.total_bytes.saturating_sub(old_buf.rgba.len());
                evicted.push(oldest_key);
            }
        }
        if budget_bytes == 0 {
            for (k, _) in self.entries.drain() {
                evicted.push(k);
            }
            self.order.clear();
            self.total_bytes = 0;
        }
        evicted
    }

    fn remove(&mut self, key: &MediaKey) -> bool {
        if let Some((buf, seq)) = self.entries.remove(key) {
            self.order.remove(&seq);
            self.total_bytes = self.total_bytes.saturating_sub(buf.rgba.len());
            true
        } else {
            false
        }
    }

    fn retain_keys(&mut self, mut keep: impl FnMut(&MediaKey) -> bool) {
        let mut drop_keys = Vec::new();
        for k in self.entries.keys() {
            if !keep(k) {
                drop_keys.push(k.clone());
            }
        }
        for k in drop_keys {
            self.remove(&k);
        }
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.total_bytes = 0;
    }
}

struct StreamingGifState {
    epoch: MediaCacheEpoch,
    current_seq: u64,
    current_frame: Option<GifFrameRgba>,
    next_due: Instant,
    ring: VecDeque<GifFrameRgba>,
    owner_worker: Option<usize>,
    refill_queued: bool,
    single_frame: bool,
}

impl StreamingGifState {
    fn buffered_frames(&self) -> usize {
        usize::from(self.current_frame.is_some()).saturating_add(self.ring.len())
    }

    fn byte_len(&self) -> usize {
        let cur = self.current_frame.as_ref().map_or(0, |f| f.rgba.len());
        self.ring
            .iter()
            .fold(cur, |acc, f| acc.saturating_add(f.rgba.len()))
    }
}

#[derive(Default)]
struct FullResRecord {
    tiled_size: Option<(u32, u32)>,
    tiled_bytes: usize,
    gpu_texture_bytes: usize,
    gif_bytes: usize,
    ephemeral_orig_bytes: usize,
    last_seq: u64,
}

impl FullResRecord {
    fn effective_bytes(&self) -> usize {
        self.tiled_bytes
            .max(self.gpu_texture_bytes)
            .saturating_add(self.gif_bytes)
            .saturating_add(self.ephemeral_orig_bytes)
    }

    fn is_empty(&self) -> bool {
        self.tiled_bytes == 0
            && self.gpu_texture_bytes == 0
            && self.gif_bytes == 0
            && self.ephemeral_orig_bytes == 0
    }
}

#[derive(Default)]
struct ResidencyState {
    config: MediaResidencyConfig,
    preview_lru: PreviewLru,
    tiled_renders: HashMap<TiledRenderKey, Arc<TiledRgbaImage>>,
    transient_sources: VecDeque<(MediaKey, MediaCacheEpoch, Arc<image::RgbaImage>)>,
    gifs: HashMap<MediaKey, GifAnimation>,
    private_gif_keys: HashSet<MediaKey>,
    gif_streams: HashMap<MediaKey, StreamingGifState>,
    records: HashMap<MediaKey, FullResRecord>,
    order: BTreeMap<u64, MediaKey>,
    next_seq: u64,
    frame_tracking_active: bool,
    active_surface_id: Option<u64>,
    surface_visible_keys: HashMap<u64, HashSet<MediaKey>>,
    surface_tiled_keys: HashMap<u64, HashSet<TiledRenderKey>>,
    viewport_visible_this_frame: HashSet<MediaKey>,
    viewport_tiled_this_frame: HashSet<TiledRenderKey>,
    pinned_keys: HashSet<MediaKey>,
    pinned_tiled_keys: HashSet<TiledRenderKey>,
    tab_expanded_keys: HashMap<TabId, HashSet<MediaKey>>,
    active_tabs: HashSet<TabId>,
    evicted_keys: HashSet<MediaKey>,
}

impl ResidencyState {
    fn bump_seq(&mut self) -> u64 {
        self.next_seq = self.next_seq.wrapping_add(1);
        self.next_seq
    }

    fn touch_record(&mut self, key: &MediaKey) -> &mut FullResRecord {
        let seq = self.bump_seq();
        let rec = self.records.entry(key.clone()).or_default();
        if rec.last_seq != 0 {
            self.order.remove(&rec.last_seq);
        }
        rec.last_seq = seq;
        self.order.insert(seq, key.clone());
        self.records.entry(key.clone()).or_default()
    }

    fn prune_empty_record(&mut self, key: &MediaKey) {
        let empty_seq = self
            .records
            .get(key)
            .and_then(|r| r.is_empty().then_some(r.last_seq));
        if let Some(seq) = empty_seq {
            self.records.remove(key);
            if seq != 0 {
                self.order.remove(&seq);
            }
        }
    }

    fn is_key_pinned_in(
        pinned_keys: &HashSet<MediaKey>,
        viewport_visible: &HashSet<MediaKey>,
        pin_scope: MediaPinScope,
        active_tabs: &HashSet<TabId>,
        tab_expanded_keys: &HashMap<TabId, HashSet<MediaKey>>,
        key: &MediaKey,
    ) -> bool {
        if pinned_keys.contains(key) || viewport_visible.contains(key) {
            return true;
        }
        if pin_scope == MediaPinScope::ActiveTabExpanded {
            return active_tabs
                .iter()
                .any(|tid| tab_expanded_keys.get(tid).is_some_and(|s| s.contains(key)));
        }
        false
    }

    fn is_key_pinned(&self, key: &MediaKey) -> bool {
        Self::is_key_pinned_in(
            &self.pinned_keys,
            &self.viewport_visible_this_frame,
            self.config.pin_scope,
            &self.active_tabs,
            &self.tab_expanded_keys,
            key,
        )
    }

    fn is_tiled_key_active(&self, cache_key: &TiledRenderKey) -> bool {
        self.pinned_tiled_keys.contains(cache_key)
            || self.viewport_tiled_this_frame.contains(cache_key)
            || self
                .surface_tiled_keys
                .values()
                .any(|set| set.contains(cache_key))
    }

    fn active_tiled_sizes_for(&self, key: &MediaKey) -> HashSet<(u32, u32)> {
        let mut sizes = HashSet::new();
        for (k, w, h) in &self.pinned_tiled_keys {
            if k == key {
                sizes.insert((*w, *h));
            }
        }
        for (k, w, h) in &self.viewport_tiled_this_frame {
            if k == key {
                sizes.insert((*w, *h));
            }
        }
        for surf_set in self.surface_tiled_keys.values() {
            for (k, w, h) in surf_set {
                if k == key {
                    sizes.insert((*w, *h));
                }
            }
        }
        sizes
    }

    fn note_tiled_key_in_active_surface(&mut self, cache_key: TiledRenderKey) {
        if !self.frame_tracking_active {
            return;
        }
        if let Some(sid) = self.active_surface_id {
            self.surface_tiled_keys
                .entry(sid)
                .or_default()
                .insert(cache_key.clone());
        } else {
            self.viewport_tiled_this_frame.insert(cache_key.clone());
        }
        self.pinned_tiled_keys.insert(cache_key);
    }

    fn remove_tiled_pins_for_key(&mut self, key: &MediaKey) {
        self.pinned_tiled_keys.retain(|(k, _, _)| k != key);
        self.viewport_tiled_this_frame.retain(|(k, _, _)| k != key);
        for surf_set in self.surface_tiled_keys.values_mut() {
            surf_set.retain(|(k, _, _)| k != key);
        }
    }

    fn tiled_bytes_for(&self, key: &MediaKey) -> usize {
        self.tiled_renders
            .iter()
            .filter(|((k, _, _), _)| k == key)
            .fold(0usize, |acc, (_, t)| acc.saturating_add(t.byte_len()))
    }

    fn refresh_pinned_tiled_keys(&mut self, consume_viewport_tiled: bool) {
        let mut union_tiled = if consume_viewport_tiled {
            std::mem::take(&mut self.viewport_tiled_this_frame)
        } else {
            self.viewport_tiled_this_frame.clone()
        };
        for surf_set in self.surface_tiled_keys.values() {
            union_tiled.extend(surf_set.iter().cloned());
        }
        self.pinned_tiled_keys = union_tiled;
        self.prune_superseded_tiled_renders();
    }

    fn insert_tiled_render(&mut self, key: MediaKey, phys_w: u32, phys_h: u32, tiled: Arc<TiledRgbaImage>) {
        // Drop any superseded `(key, old_w, old_h)` render for the same MediaKey unless that
        // `(key, old_w, old_h)` size is also actively rendered in a live surface pass (e.g.
        // main post + nested quote reply or multi-window at different widths).
        let active_sizes = self.active_tiled_sizes_for(&key);
        self.tiled_renders.retain(|(k, w, h), _| {
            k != &key || (*w == phys_w && *h == phys_h) || active_sizes.contains(&(*w, *h))
        });
        self.tiled_renders
            .insert((key.clone(), phys_w, phys_h), tiled);
        let total_bytes = self.tiled_bytes_for(&key);
        let rec = self.touch_record(&key);
        rec.tiled_size = Some((phys_w, phys_h));
        rec.tiled_bytes = total_bytes;
    }

    fn prune_superseded_tiled_renders(&mut self) {
        let mut counts: HashMap<MediaKey, usize> = HashMap::new();
        for (k, _, _) in self.tiled_renders.keys() {
            *counts.entry(k.clone()).or_insert(0) += 1;
        }
        let multi_keys: HashSet<MediaKey> = counts
            .into_iter()
            .filter_map(|(k, n)| (n > 1).then_some(k))
            .collect();
        if multi_keys.is_empty() {
            return;
        }
        let active_sizes = &self.pinned_tiled_keys;
        let records = &self.records;
        self.tiled_renders.retain(|(k, w, h), _| {
            if !multi_keys.contains(k) {
                return true;
            }
            let probe = (k.clone(), *w, *h);
            if active_sizes.contains(&probe) {
                return true;
            }
            // Keep at least the most recently recorded size if none are currently pinned.
            let any_active_for_k = active_sizes.iter().any(|(ak, _, _)| ak == k);
            if any_active_for_k {
                false
            } else {
                records
                    .get(k)
                    .and_then(|r| r.tiled_size)
                    .is_some_and(|(rw, rh)| rw == *w && rh == *h)
            }
        });
        for k in multi_keys {
            let total_bytes = self.tiled_bytes_for(&k);
            let retained_size = self
                .tiled_renders
                .keys()
                .find(|(tk, _, _)| tk == &k)
                .map(|(_, w, h)| (*w, *h));
            if let Some(rec) = self.records.get_mut(&k) {
                rec.tiled_bytes = total_bytes;
                if let Some(cur_sz) = rec.tiled_size
                    && !self.tiled_renders.contains_key(&(k.clone(), cur_sz.0, cur_sz.1))
                {
                    rec.tiled_size = retained_size;
                }
            }
        }
    }

    fn insert_transient_source(
        &mut self,
        key: MediaKey,
        epoch: MediaCacheEpoch,
        img: Arc<image::RgbaImage>,
    ) {
        self.transient_sources.retain(|(k, _, _)| k != &key);
        while self.transient_sources.len() >= MAX_INTRA_FRAME_DECODE_COALESCE {
            self.transient_sources.pop_front();
        }
        self.transient_sources.push_back((key, epoch, img));
    }

    fn trim_transient_sources_after_frame(&mut self) {
        if self.config.policy == MediaResidencyPolicy::EvictOnCollapse {
            let pinned = &self.pinned_keys;
            let visible = &self.viewport_visible_this_frame;
            let scope = self.config.pin_scope;
            let active = &self.active_tabs;
            let tab_exp = &self.tab_expanded_keys;
            self.transient_sources.retain(|(k, _, _)| {
                Self::is_key_pinned_in(pinned, visible, scope, active, tab_exp, k)
            });
        }
        while self.transient_sources.len() > 1 {
            self.transient_sources.pop_front();
        }
        if let Some((_, _, img)) = self.transient_sources.front() {
            let raw_bytes = img.as_raw().len();
            if raw_bytes > MAX_ACTIVE_RESIZE_SOURCE_BYTES
                || raw_bytes > self.config.effective_warm_budget_bytes()
            {
                self.transient_sources.clear();
            }
        }
    }

    fn remove_full_res_key_internal(
        &mut self,
        key: &MediaKey,
        evicted_ephemeral_originals: &mut Vec<String>,
        emit_adapter_eviction: bool,
    ) {
        let prev_tiled_len = self.tiled_renders.len();
        self.tiled_renders.retain(|(k, _, _), _| k != key);
        let removed_tiled = self.tiled_renders.len() != prev_tiled_len;
        let prev_transient_len = self.transient_sources.len();
        self.transient_sources.retain(|(k, _, _)| k != key);
        let removed_transient = self.transient_sources.len() != prev_transient_len;
        let removed_gif = self.gifs.remove(key).is_some()
            | self.private_gif_keys.remove(key)
            | self.gif_streams.remove(key).is_some();
        self.pinned_keys.remove(key);
        self.remove_tiled_pins_for_key(key);
        self.viewport_visible_this_frame.remove(key);
        let mut kept_compressed_only = false;
        let mut had_decoded_payload = removed_tiled || removed_transient || removed_gif;
        if let Some(rec) = self.records.remove(key) {
            if rec.last_seq != 0 {
                self.order.remove(&rec.last_seq);
            }
            if rec.effective_bytes() > rec.ephemeral_orig_bytes {
                had_decoded_payload = true;
            }
            let still_expanded_in_live_tab =
                self.tab_expanded_keys.values().any(|keys| keys.contains(key));
            if rec.ephemeral_orig_bytes > 0
                && !still_expanded_in_live_tab
                && let Some(ephem) = key.as_ephemeral_key()
            {
                evicted_ephemeral_originals.push(ephem.to_string());
            } else if rec.ephemeral_orig_bytes > 0 && still_expanded_in_live_tab {
                // Keep compressed ephemeral bytes resident while still expanded in a live tab so
                // scrolling back can re-decode instead of sticking permanently on a stretched thumbnail.
                let kept = FullResRecord {
                    ephemeral_orig_bytes: rec.ephemeral_orig_bytes,
                    last_seq: rec.last_seq,
                    ..Default::default()
                };
                if kept.last_seq != 0 {
                    self.order.insert(kept.last_seq, key.clone());
                }
                self.records.insert(key.clone(), kept);
                kept_compressed_only = true;
            }
        }
        if emit_adapter_eviction && (!kept_compressed_only || had_decoded_payload) {
            self.evicted_keys.insert(key.clone());
        }
    }

    fn unpinned_warm_bytes(&self) -> usize {
        self.records
            .iter()
            .filter(|(k, _)| !self.is_key_pinned(k))
            .fold(0usize, |acc, (_, r)| acc.saturating_add(r.effective_bytes()))
    }

    fn is_live_expanded_compressed_only(&self, key: &MediaKey) -> bool {
        self.records.get(key).is_some_and(|rec| {
            rec.ephemeral_orig_bytes > 0
                && rec.effective_bytes() == rec.ephemeral_orig_bytes
                && self.tab_expanded_keys.values().any(|keys| keys.contains(key))
        })
    }

    fn enforce_budgets(&mut self) -> Vec<String> {
        let mut evicted_ephemeral_originals = Vec::new();
        let preview_evicted = self
            .preview_lru
            .trim_to(self.config.thumbnail_budget_bytes);
        for pk in preview_evicted {
            if !self.is_key_pinned(&pk) {
                self.evicted_keys.insert(pk);
            }
        }

        // Drop streaming GIF decoders immediately once a GIF leaves the pinned set when frame
        // tracking is active or when policy is EvictOnCollapse.
        if self.frame_tracking_active || self.config.policy == MediaResidencyPolicy::EvictOnCollapse
        {
            let stale_stream_keys: Vec<MediaKey> = self
                .gif_streams
                .keys()
                .filter(|k| !self.is_key_pinned(k))
                .cloned()
                .collect();
            for sk in stale_stream_keys {
                self.gif_streams.remove(&sk);
                let fallback_gif_bytes = self.gifs.get(&sk).map_or(0, GifAnimation::byte_len);
                if let Some(rec) = self.records.get_mut(&sk) {
                    rec.gif_bytes = fallback_gif_bytes;
                }
                self.prune_empty_record(&sk);
                self.evicted_keys.insert(sk);
            }
        }

        let warm_budget = self.config.effective_warm_budget_bytes();
        let mut unpinned_bytes = self.unpinned_warm_bytes();
        if unpinned_bytes <= warm_budget && warm_budget > 0 {
            return evicted_ephemeral_originals;
        }

        let candidate_keys: Vec<MediaKey> = self
            .order
            .values()
            .filter(|k| !self.is_key_pinned(k) && !self.is_live_expanded_compressed_only(k))
            .cloned()
            .collect();

        for key in candidate_keys {
            if warm_budget > 0 && unpinned_bytes <= warm_budget {
                break;
            }
            let cost = self
                .records
                .get(&key)
                .map_or(0, FullResRecord::effective_bytes);
            self.remove_full_res_key_internal(&key, &mut evicted_ephemeral_originals, true);
            unpinned_bytes = unpinned_bytes.saturating_sub(cost);
        }

        if warm_budget == 0 {
            let pinned = &self.pinned_keys;
            let visible = &self.viewport_visible_this_frame;
            let scope = self.config.pin_scope;
            let active = &self.active_tabs;
            let tab_exp = &self.tab_expanded_keys;
            self.transient_sources.retain(|(k, _, _)| {
                Self::is_key_pinned_in(pinned, visible, scope, active, tab_exp, k)
            });
        }
        evicted_ephemeral_originals
    }
}

struct PendingTiledJob {
    phys_w: u32,
    phys_h: u32,
    epoch: MediaCacheEpoch,
    ready_at: Instant,
}

enum WorkerJob {
    Tiled(MediaKey, PendingTiledJob),
    DirectGpu(MediaKey, MediaCacheEpoch),
    Preview(MediaKey, MediaCacheEpoch),
    GifRefill(MediaKey, MediaCacheEpoch),
}

#[derive(Default)]
struct WorkerQueue {
    tiled_order: VecDeque<TiledRenderKey>,
    tiled_jobs: HashMap<TiledRenderKey, PendingTiledJob>,
    direct_gpu_order: VecDeque<MediaKey>,
    direct_gpu_jobs: HashMap<MediaKey, MediaCacheEpoch>,
    preview_order: VecDeque<MediaKey>,
    preview_jobs: HashMap<MediaKey, MediaCacheEpoch>,
    gif_order: VecDeque<MediaKey>,
    gif_jobs: HashMap<MediaKey, (MediaCacheEpoch, Option<usize>)>,
    active_tiled_keys: HashSet<MediaKey>,
    active_jobs: usize,
    shutdown: bool,
}

impl WorkerQueue {
    fn is_idle(&self) -> bool {
        self.tiled_jobs.is_empty()
            && self.direct_gpu_jobs.is_empty()
            && self.preview_jobs.is_empty()
            && self.gif_jobs.is_empty()
            && self.active_jobs == 0
    }

    fn enqueue_direct_gpu(&mut self, key: MediaKey, epoch: MediaCacheEpoch) {
        if self.direct_gpu_jobs.insert(key.clone(), epoch).is_none() {
            self.direct_gpu_order.push_back(key);
        }
    }

    fn enqueue_preview(&mut self, key: MediaKey, epoch: MediaCacheEpoch) {
        if self.preview_jobs.insert(key.clone(), epoch).is_none() {
            self.preview_order.push_back(key);
        }
    }

    fn enqueue_gif_refill(
        &mut self,
        key: MediaKey,
        epoch: MediaCacheEpoch,
        owner_worker: Option<usize>,
    ) {
        if self
            .gif_jobs
            .insert(key.clone(), (epoch, owner_worker))
            .is_none()
        {
            self.gif_order.push_back(key);
        }
    }

    fn enqueue_tiled(
        &mut self,
        key: MediaKey,
        phys_w: u32,
        phys_h: u32,
        epoch: MediaCacheEpoch,
        has_prior_tiled: bool,
        active_sizes_for_key: &HashSet<(u32, u32)>,
    ) {
        let now = Instant::now();
        let cache_key = (key.clone(), phys_w, phys_h);
        if let Some(existing) = self.tiled_jobs.get_mut(&cache_key) {
            if existing.epoch == epoch {
                return;
            }
            existing.epoch = epoch;
            existing.ready_at = now;
            return;
        }
        // Coalesce superseded resize jobs for the same key (sizes no longer active in the
        // current frame), while keeping distinct simultaneous active sizes (e.g. main post +
        // nested quote reply) queued independently without livelock.
        let prev_len = self.tiled_jobs.len();
        self.tiled_jobs.retain(|(k, w, h), _| {
            k != &key || (*w == phys_w && *h == phys_h) || active_sizes_for_key.contains(&(*w, *h))
        });
        let replaced_resize = self.tiled_jobs.len() != prev_len;
        if replaced_resize {
            self.tiled_order.retain(|ck| self.tiled_jobs.contains_key(ck));
        }
        let is_multi_size = active_sizes_for_key.len() > 1;
        let was_resize = replaced_resize
            || (!is_multi_size && (has_prior_tiled || self.active_tiled_keys.contains(&key)));
        let ready_at = if was_resize {
            now + RESIZE_SETTLE_DEBOUNCE
        } else {
            now
        };
        self.tiled_jobs.insert(
            cache_key.clone(),
            PendingTiledJob {
                phys_w,
                phys_h,
                epoch,
                ready_at,
            },
        );
        self.tiled_order.push_back(cache_key);
    }

    fn remove_key(&mut self, key: &MediaKey) {
        self.tiled_jobs.retain(|(k, _, _), _| k != key);
        self.tiled_order.retain(|(k, _, _)| k != key);
        self.direct_gpu_jobs.remove(key);
        self.direct_gpu_order.retain(|k| k != key);
        self.preview_jobs.remove(key);
        self.preview_order.retain(|k| k != key);
        self.gif_jobs.remove(key);
        self.gif_order.retain(|k| k != key);
    }

    fn purge_private(&mut self, purged_keys: &HashSet<MediaKey>) {
        self.tiled_jobs
            .retain(|(k, _, _), _| !k.is_ephemeral() && !purged_keys.contains(k));
        self.tiled_order
            .retain(|(k, _, _)| !k.is_ephemeral() && !purged_keys.contains(k));
        self.direct_gpu_jobs
            .retain(|k, _| !k.is_ephemeral() && !purged_keys.contains(k));
        self.direct_gpu_order
            .retain(|k| !k.is_ephemeral() && !purged_keys.contains(k));
        self.preview_jobs
            .retain(|k, _| !k.is_ephemeral() && !purged_keys.contains(k));
        self.preview_order
            .retain(|k| !k.is_ephemeral() && !purged_keys.contains(k));
        self.gif_jobs
            .retain(|k, _| !k.is_ephemeral() && !purged_keys.contains(k));
        self.gif_order
            .retain(|k| !k.is_ephemeral() && !purged_keys.contains(k));
    }

    fn clear_all(&mut self) {
        self.tiled_jobs.clear();
        self.tiled_order.clear();
        self.direct_gpu_jobs.clear();
        self.direct_gpu_order.clear();
        self.preview_jobs.clear();
        self.preview_order.clear();
        self.gif_jobs.clear();
        self.gif_order.clear();
    }

    fn pop_ready_job(&mut self, worker_idx: usize, now: Instant) -> Option<WorkerJob> {
        let gif_len = self.gif_order.len();
        for _ in 0..gif_len {
            let Some(key) = self.gif_order.pop_front() else {
                break;
            };
            let Some((epoch, owner)) = self.gif_jobs.remove(&key) else {
                continue;
            };
            if owner.is_none() || owner == Some(worker_idx) {
                self.active_jobs = self.active_jobs.saturating_add(1);
                return Some(WorkerJob::GifRefill(key, epoch));
            }
            self.gif_jobs.insert(key.clone(), (epoch, owner));
            self.gif_order.push_back(key);
        }

        while let Some(key) = self.direct_gpu_order.pop_front() {
            if let Some(epoch) = self.direct_gpu_jobs.remove(&key) {
                self.active_jobs = self.active_jobs.saturating_add(1);
                return Some(WorkerJob::DirectGpu(key, epoch));
            }
        }
        while let Some(key) = self.preview_order.pop_front() {
            if let Some(epoch) = self.preview_jobs.remove(&key) {
                self.active_jobs = self.active_jobs.saturating_add(1);
                return Some(WorkerJob::Preview(key, epoch));
            }
        }
        let len = self.tiled_order.len();
        for _ in 0..len {
            let cache_key = self.tiled_order.pop_front()?;
            let Some(job) = self.tiled_jobs.remove(&cache_key) else {
                continue;
            };
            if job.ready_at <= now && !self.active_tiled_keys.contains(&cache_key.0) {
                self.active_jobs = self.active_jobs.saturating_add(1);
                self.active_tiled_keys.insert(cache_key.0.clone());
                return Some(WorkerJob::Tiled(cache_key.0, job));
            }
            self.tiled_jobs.insert(cache_key.clone(), job);
            self.tiled_order.push_back(cache_key);
        }
        None
    }

    fn next_wait_duration(&self, worker_idx: usize, now: Instant) -> Option<Duration> {
        let has_claimable_gif = self
            .gif_jobs
            .values()
            .any(|(_, owner)| owner.is_none() || *owner == Some(worker_idx));
        if has_claimable_gif || !self.direct_gpu_jobs.is_empty() || !self.preview_jobs.is_empty() {
            return Some(Duration::ZERO);
        }
        self.tiled_jobs
            .iter()
            .filter(|((k, _, _), _)| !self.active_tiled_keys.contains(k))
            .map(|(_, j)| j.ready_at.saturating_duration_since(now))
            .min()
    }
}

#[derive(Default)]
struct WorkerScratch {
    pixel_scratch: Vec<u8>,
    gif_decoders: HashMap<MediaKey, (MediaCacheEpoch, image::Frames<'static>)>,
}

impl WorkerScratch {
    fn trim_idle(&mut self, active_stream_keys: &HashSet<MediaKey>) {
        if self.pixel_scratch.capacity() > WORKER_SCRATCH_RETAIN_CAP_BYTES {
            self.pixel_scratch = Vec::new();
        } else {
            self.pixel_scratch.clear();
        }
        self.gif_decoders
            .retain(|k, _| active_stream_keys.contains(k));
    }
}

struct MediaStoreShared {
    epochs: RwLock<EpochTracker>,
    private_bytes: SharedPrivateBytes,
    ephemeral_scopes: RwLock<EphemeralScopeRegistry>,
    full_dimensions: RwLock<HashMap<MediaKey, (u32, u32)>>,
    residency: Mutex<ResidencyState>,
    pending_gpu_decodes: Mutex<PendingGpuDecodeList>,
    inflight_decodes: Mutex<HashSet<MediaKey>>,
    decode_condvar: Condvar,
    queue: Mutex<WorkerQueue>,
    condvar: Condvar,
    idle_condvar: Condvar,
    completion_notify: Arc<tokio::sync::Notify>,
}

struct InflightDecodeGuard<'a> {
    shared: &'a MediaStoreShared,
    key: MediaKey,
}

impl Drop for InflightDecodeGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut inflight) = self.shared.inflight_decodes.lock() {
            inflight.remove(&self.key);
            let now_empty = inflight.is_empty();
            drop(inflight);
            self.shared.decode_condvar.notify_all();
            if now_empty
                && let Ok(q) = self.shared.queue.lock()
                && q.is_idle()
            {
                self.shared.idle_condvar.notify_all();
            }
        }
    }
}

impl MediaStoreShared {
    fn new(private_bytes: SharedPrivateBytes) -> Self {
        Self {
            epochs: RwLock::new(EpochTracker::default()),
            private_bytes,
            ephemeral_scopes: RwLock::new(EphemeralScopeRegistry::default()),
            full_dimensions: RwLock::new(HashMap::new()),
            residency: Mutex::new(ResidencyState::default()),
            pending_gpu_decodes: Mutex::new(Vec::new()),
            inflight_decodes: Mutex::new(HashSet::new()),
            decode_condvar: Condvar::new(),
            queue: Mutex::new(WorkerQueue::default()),
            condvar: Condvar::new(),
            idle_condvar: Condvar::new(),
            completion_notify: Arc::new(tokio::sync::Notify::new()),
        }
    }

    fn has_inflight_decodes(&self) -> bool {
        self.inflight_decodes
            .lock()
            .ok()
            .is_some_and(|g| !g.is_empty())
    }

    fn has_private_bytes(&self, key: &MediaKey) -> bool {
        let Some(ephemeral_key) = key.as_ephemeral_key() else {
            return false;
        };
        self.private_bytes
            .read()
            .ok()
            .is_some_and(|guard| guard.contains_key(ephemeral_key))
    }

    fn is_epoch_valid_under_lock(
        &self,
        ep: &EpochTracker,
        key: &MediaKey,
        expected: MediaCacheEpoch,
    ) -> bool {
        ep.matches(key, expected) && (!key.is_ephemeral() || self.has_private_bytes(key))
    }

    fn apply_evicted_ephemeral_originals(&self, ephem_keys: Vec<String>) {
        if ephem_keys.is_empty() {
            return;
        }
        if let Ok(mut ep) = self.epochs.write() {
            if let Ok(mut pbytes) = self.private_bytes.write() {
                for k in &ephem_keys {
                    pbytes.remove(k);
                }
            }
            if let Ok(mut scopes) = self.ephemeral_scopes.write() {
                for k in &ephem_keys {
                    scopes.remove_key(k);
                }
            }
            for k in ephem_keys {
                let mk = MediaKey::Ephemeral(k);
                ep.bump_key(&mk);
                if let Ok(mut dim_guard) = self.full_dimensions.write() {
                    dim_guard.remove(&mk);
                }
                if let Ok(mut q) = self.queue.lock() {
                    q.remove_key(&mk);
                }
            }
        }
    }

    fn evict_key_caches_under_epoch_write(&self, key: &MediaKey, emit_adapter_eviction: bool) {
        if let Ok(mut dim_guard) = self.full_dimensions.write() {
            dim_guard.remove(key);
        }
        if let Ok(mut res) = self.residency.lock() {
            res.preview_lru.remove(key);
            let mut unused = Vec::new();
            res.remove_full_res_key_internal(key, &mut unused, emit_adapter_eviction);
        }
        if let Ok(mut p_guard) = self.pending_gpu_decodes.lock() {
            p_guard.retain(|(k, _, _)| k != key);
        }
        if let Ok(mut q) = self.queue.lock() {
            q.remove_key(key);
            if q.is_idle() && !self.has_inflight_decodes() {
                self.idle_condvar.notify_all();
            }
        }
    }

    fn lookup_transient_full_image(
        &self,
        key: &MediaKey,
        expected_epoch: MediaCacheEpoch,
    ) -> Result<Option<Arc<image::RgbaImage>>, ()> {
        let Ok(ep) = self.epochs.read() else {
            return Err(());
        };
        if !self.is_epoch_valid_under_lock(&ep, key, expected_epoch) {
            return Err(());
        }
        let cached = self.residency.lock().ok().and_then(|res| {
            res.transient_sources
                .iter()
                .find(|(k, ep_tok, _)| k == key && *ep_tok == expected_epoch)
                .map(|(_, _, img)| Arc::clone(img))
        });
        Ok(cached)
    }

    fn decode_or_get_full_image(
        &self,
        key: &MediaKey,
        expected_epoch: MediaCacheEpoch,
        cache_result: bool,
        scratch: Option<&mut Vec<u8>>,
    ) -> Option<Arc<image::RgbaImage>> {
        let _decode_guard = loop {
            match self.lookup_transient_full_image(key, expected_epoch) {
                Ok(Some(existing)) => return Some(existing),
                Ok(None) => {}
                Err(()) => return None,
            }

            let Ok(mut inflight) = self.inflight_decodes.lock() else {
                return None;
            };
            if inflight.contains(key) {
                match self.decode_condvar.wait(inflight) {
                    Ok(_) => continue,
                    Err(_) => return None,
                }
            }
            inflight.insert(key.clone());
            break InflightDecodeGuard {
                shared: self,
                key: key.clone(),
            };
        };

        match self.lookup_transient_full_image(key, expected_epoch) {
            Ok(Some(existing)) => return Some(existing),
            Ok(None) => {}
            Err(()) => return None,
        }

        let decoded = match key {
            MediaKey::Ephemeral(ephem) => self
                .private_bytes
                .read()
                .ok()
                .and_then(|g| g.get(ephem).cloned())
                .and_then(|bytes| {
                    decode_image_with_limits(
                        &bytes,
                        MAX_DECODE_IMAGE_DIM,
                        MAX_DECODE_ALLOC_BYTES,
                    )
                    .ok()
                }),
            MediaKey::Disk(path) => decode_dynamic_image_from_path(path),
        }?;
        let rgba = decoded.into_rgba8();
        if rgba.width() == 0 || rgba.height() == 0 {
            return None;
        }
        let dims = (rgba.width(), rgba.height());
        let needs_preview = cache_result
            && self
                .residency
                .lock()
                .ok()
                .is_some_and(|res| !res.preview_lru.entries.contains_key(key));
        let capped_opt = if needs_preview {
            let mut copy_vec = scratch.map(std::mem::take).unwrap_or_default();
            copy_vec.clear();
            copy_vec.extend_from_slice(rgba.as_raw());
            cap_rgba_buffer(dims.0, dims.1, copy_vec)
        } else {
            None
        };
        let shared = Arc::new(rgba);

        let Ok(ep) = self.epochs.read() else {
            return None;
        };
        if !self.is_epoch_valid_under_lock(&ep, key, expected_epoch) {
            return None;
        }

        if let Ok(mut dim_guard) = self.full_dimensions.write() {
            if dim_guard.len() >= MAX_DIMENSION_CACHE_ENTRIES {
                dim_guard.clear();
            }
            dim_guard.insert(key.clone(), dims);
        }
        if cache_result {
            let evicted_origs = if let Ok(mut res) = self.residency.lock() {
                if let Some(capped) = capped_opt {
                    let thumb_budget = res.config.thumbnail_budget_bytes;
                    let ev = res.preview_lru.insert(key.clone(), capped, thumb_budget);
                    for pk in ev {
                        if !res.is_key_pinned(&pk) {
                            res.evicted_keys.insert(pk);
                        }
                    }
                }
                res.insert_transient_source(key.clone(), expected_epoch, Arc::clone(&shared));
                res.enforce_budgets()
            } else {
                Vec::new()
            };
            drop(ep);
            self.apply_evicted_ephemeral_originals(evicted_origs);
        }
        Some(shared)
    }

    fn process_tiled_job(
        &self,
        key: MediaKey,
        phys_w: u32,
        phys_h: u32,
        expected_epoch: MediaCacheEpoch,
        scratch: &mut WorkerScratch,
    ) {
        let cache_key = (key.clone(), phys_w, phys_h);
        if self
            .residency
            .lock()
            .ok()
            .is_some_and(|res| res.tiled_renders.contains_key(&cache_key))
        {
            return;
        }
        let Some(src) = self.decode_or_get_full_image(
            &key,
            expected_epoch,
            true,
            Some(&mut scratch.pixel_scratch),
        ) else {
            return;
        };
        // Never CPU-upscale above source natural pixels (prevents RAM blowup at >100% zoom or HiDPI).
        let eff_w = phys_w.min(src.width().max(1));
        let eff_h = phys_h.min(src.height().max(1));
        let tiled = if src.width() == eff_w && src.height() == eff_h {
            slice_rgba_into_sync_tiles(&src)
        } else {
            let resampled = image::imageops::resize(
                &*src,
                eff_w,
                eff_h,
                image::imageops::FilterType::Lanczos3,
            );
            slice_rgba_into_sync_tiles(&resampled)
        };
        let shared = Arc::new(tiled);
        let mut evicted_origs = Vec::new();
        let inserted = if let Ok(ep) = self.epochs.read() {
            if self.is_epoch_valid_under_lock(&ep, &key, expected_epoch) {
                if let Ok(mut res) = self.residency.lock() {
                    res.insert_tiled_render(key.clone(), phys_w, phys_h, shared);
                    evicted_origs = res.enforce_budgets();
                }
                true
            } else {
                false
            }
        } else {
            false
        };
        self.apply_evicted_ephemeral_originals(evicted_origs);
        if inserted {
            self.completion_notify.notify_one();
        }
    }

    fn process_direct_gpu_job(
        &self,
        key: MediaKey,
        expected_epoch: MediaCacheEpoch,
        scratch: &mut WorkerScratch,
    ) {
        let Some(src) = self.decode_or_get_full_image(
            &key,
            expected_epoch,
            true,
            Some(&mut scratch.pixel_scratch),
        ) else {
            return;
        };
        let tex_bytes = (src.width() as usize)
            .saturating_mul(src.height() as usize)
            .saturating_mul(4);
        let mut evicted_origs = Vec::new();
        let queued = if let Ok(ep) = self.epochs.read() {
            if self.is_epoch_valid_under_lock(&ep, &key, expected_epoch) {
                if let Ok(mut res) = self.residency.lock() {
                    let rec = res.touch_record(&key);
                    rec.gpu_texture_bytes = tex_bytes;
                    evicted_origs = res.enforce_budgets();
                }
                if let Ok(mut pending) = self.pending_gpu_decodes.lock() {
                    pending.retain(|(k, _, _)| k != &key);
                    pending.push((key, expected_epoch, src));
                }
                true
            } else {
                false
            }
        } else {
            false
        };
        self.apply_evicted_ephemeral_originals(evicted_origs);
        if queued {
            self.completion_notify.notify_one();
        }
    }

    fn process_preview_job(&self, key: MediaKey, expected_epoch: MediaCacheEpoch) {
        if let Ok(ep) = self.epochs.read()
            && !self.is_epoch_valid_under_lock(&ep, &key, expected_epoch)
        {
            return;
        }
        if let Ok(res) = self.residency.lock()
            && res.preview_lru.entries.contains_key(&key)
        {
            return;
        }
        let decoded = match &key {
            MediaKey::Ephemeral(id) => self
                .private_bytes
                .read()
                .ok()
                .and_then(|g| g.get(id).cloned())
                .and_then(|bytes| load_capped_rgba_from_bytes(&bytes)),
            MediaKey::Disk(path) => try_load_capped_rgba_from_path(path),
        };
        let Some(decoded) = decoded else {
            return;
        };
        let stored = if let Ok(ep) = self.epochs.read() {
            if self.is_epoch_valid_under_lock(&ep, &key, expected_epoch) {
                if let Ok(mut res) = self.residency.lock() {
                    let budget = res.config.thumbnail_budget_bytes;
                    let ev = res.preview_lru.insert(key, decoded, budget);
                    for pk in ev {
                        if !res.is_key_pinned(&pk) {
                            res.evicted_keys.insert(pk);
                        }
                    }
                    true
                } else {
                    false
                }
            } else {
                false
            }
        } else {
            false
        };
        if stored {
            self.completion_notify.notify_one();
        }
    }

    fn open_gif_frames_iterator(&self, key: &MediaKey) -> Option<image::Frames<'static>> {
        match key {
            MediaKey::Disk(path) => {
                let file = File::open(path).ok()?;
                let reader = BufReader::new(file);
                let dec = GifDecoder::new(reader).ok()?;
                let (w, h) = dec.dimensions();
                GifAnimation::validate_gif_canvas_dims(w, h).ok()?;
                Some(dec.into_frames())
            }
            MediaKey::Ephemeral(ephem) => {
                let bytes = self
                    .private_bytes
                    .read()
                    .ok()
                    .and_then(|g| g.get(ephem).cloned())?;
                let dec = GifDecoder::new(Cursor::new(bytes)).ok()?;
                let (w, h) = dec.dimensions();
                GifAnimation::validate_gif_canvas_dims(w, h).ok()?;
                Some(dec.into_frames())
            }
        }
    }

    fn process_gif_refill_job(
        &self,
        worker_idx: usize,
        key: MediaKey,
        expected_epoch: MediaCacheEpoch,
        scratch: &mut WorkerScratch,
    ) {
        let needed = {
            let Ok(ep) = self.epochs.read() else {
                return;
            };
            if !self.is_epoch_valid_under_lock(&ep, &key, expected_epoch) {
                scratch.gif_decoders.remove(&key);
                return;
            }
            let Ok(mut res) = self.residency.lock() else {
                return;
            };
            let Some(st) = res.gif_streams.get_mut(&key) else {
                scratch.gif_decoders.remove(&key);
                return;
            };
            if st.epoch != expected_epoch || st.single_frame {
                st.refill_queued = false;
                return;
            }
            st.owner_worker = Some(worker_idx);
            let target = if st.current_frame.is_none() {
                STREAMING_GIF_RING_FRAMES + 1
            } else {
                STREAMING_GIF_RING_FRAMES.saturating_sub(st.ring.len())
            };
            if target == 0 {
                st.refill_queued = false;
                return;
            }
            target
        };

        let needs_reopen = scratch
            .gif_decoders
            .get(&key)
            .is_none_or(|(ep_tok, _)| *ep_tok != expected_epoch);
        if needs_reopen {
            let Some(iter) = self.open_gif_frames_iterator(&key) else {
                if let Ok(mut res) = self.residency.lock() {
                    res.gif_streams.remove(&key);
                }
                return;
            };
            scratch.gif_decoders.insert(key.clone(), (expected_epoch, iter));
        }

        let mut decoded_batch = Vec::with_capacity(needed);
        let mut detected_single_frame = false;
        for step in 0..needed {
            let next_raw = scratch
                .gif_decoders
                .get_mut(&key)
                .and_then(|(_, it)| it.next());
            match next_raw {
                Some(Ok(frame)) => decoded_batch.push(decode_gif_frame(frame)),
                None => {
                    // End of GIF sequence: loop back to frame 0 cleanly!
                    let had_only_one = step == 1 && !decoded_batch.is_empty();
                    scratch.gif_decoders.remove(&key);
                    if had_only_one {
                        detected_single_frame = true;
                        break;
                    }
                    let Some(mut fresh_iter) = self.open_gif_frames_iterator(&key) else {
                        break;
                    };
                    match fresh_iter.next() {
                        Some(Ok(first)) => {
                            let second_probe = fresh_iter.next();
                            decoded_batch.push(decode_gif_frame(first));
                            match second_probe {
                                Some(Ok(second)) => {
                                    if decoded_batch.len() < needed {
                                        decoded_batch.push(decode_gif_frame(second));
                                    }
                                    scratch
                                        .gif_decoders
                                        .insert(key.clone(), (expected_epoch, fresh_iter));
                                }
                                _ => {
                                    detected_single_frame = true;
                                    break;
                                }
                            }
                        }
                        _ => break,
                    }
                }
                Some(Err(_)) => {
                    scratch.gif_decoders.remove(&key);
                    break;
                }
            }
        }

        if decoded_batch.is_empty() {
            if let Ok(mut res) = self.residency.lock()
                && let Some(st) = res.gif_streams.get_mut(&key)
            {
                st.refill_queued = false;
            }
            return;
        }

        let first_dims = (decoded_batch[0].width, decoded_batch[0].height);
        if let Ok(mut dim_guard) = self.full_dimensions.write() {
            dim_guard.entry(key.clone()).or_insert(first_dims);
        }

        let mut evicted_origs = Vec::new();
        let mut notify_ui = false;
        if let Ok(ep) = self.epochs.read()
            && self.is_epoch_valid_under_lock(&ep, &key, expected_epoch)
            && let Ok(mut res) = self.residency.lock()
        {
            if let Some(st) = res.gif_streams.get_mut(&key)
                && st.epoch == expected_epoch
            {
                let mut iter = decoded_batch.into_iter();
                if st.current_frame.is_none()
                    && let Some(first) = iter.next()
                {
                    st.next_due = Instant::now() + first.delay;
                    st.current_frame = Some(first);
                    st.current_seq = st.current_seq.wrapping_add(1);
                    notify_ui = true;
                }
                for f in iter {
                    if st.ring.len() < STREAMING_GIF_RING_FRAMES {
                        st.ring.push_back(f);
                    }
                }
                if detected_single_frame {
                    st.single_frame = true;
                    st.ring.clear();
                    scratch.gif_decoders.remove(&key);
                }
                st.refill_queued = false;
                let bytes = st.byte_len();
                let rec = res.touch_record(&key);
                rec.gif_bytes = bytes;
                evicted_origs = res.enforce_budgets();
            } else {
                scratch.gif_decoders.remove(&key);
            }
        }
        self.apply_evicted_ephemeral_originals(evicted_origs);
        if notify_ui {
            self.completion_notify.notify_one();
        }
    }
}

struct MediaWorkerOwner {
    shared: Arc<MediaStoreShared>,
    worker_count: usize,
    join_handles: Mutex<Vec<std::thread::JoinHandle<()>>>,
}

impl MediaWorkerOwner {
    fn new(private_bytes: SharedPrivateBytes) -> Self {
        Self {
            shared: Arc::new(MediaStoreShared::new(private_bytes)),
            worker_count: crate::plugin::default_io_worker_threads(),
            join_handles: Mutex::new(Vec::new()),
        }
    }

    fn ensure_spawned(&self) {
        let Ok(mut jh_guard) = self.join_handles.lock() else {
            return;
        };
        if !jh_guard.is_empty() {
            return;
        }
        let count = self.worker_count.max(2);
        let mut handles = Vec::with_capacity(count);
        for idx in 0..count {
            let shared = Arc::clone(&self.shared);
            if let Ok(handle) = std::thread::Builder::new()
                .name(format!("scry-media-worker-{idx}"))
                .spawn(move || Self::worker_loop(idx, shared))
            {
                handles.push(handle);
            }
        }
        *jh_guard = handles;
    }

    fn worker_loop(worker_idx: usize, shared: Arc<MediaStoreShared>) {
        let mut scratch = WorkerScratch::default();
        loop {
            let job_item = {
                let Ok(mut q) = shared.queue.lock() else {
                    return;
                };
                loop {
                    if q.shutdown {
                        return;
                    }
                    let now = Instant::now();
                    if let Some(ready) = q.pop_ready_job(worker_idx, now) {
                        break ready;
                    }
                    if let Some(wait_dur) = q.next_wait_duration(worker_idx, now) {
                        match shared.condvar.wait_timeout(q, wait_dur) {
                            Ok((next_q, _)) => q = next_q,
                            Err(_) => return,
                        }
                    } else {
                        if q.is_idle() && !shared.has_inflight_decodes() {
                            shared.idle_condvar.notify_all();
                        }
                        if !scratch.gif_decoders.is_empty()
                            || scratch.pixel_scratch.capacity() > WORKER_SCRATCH_RETAIN_CAP_BYTES
                        {
                            drop(q);
                            let active_gif_keys: HashSet<MediaKey> = shared
                                .residency
                                .lock()
                                .ok()
                                .map(|r| r.gif_streams.keys().cloned().collect())
                                .unwrap_or_default();
                            scratch.trim_idle(&active_gif_keys);
                            let Ok(re_q) = shared.queue.lock() else {
                                return;
                            };
                            q = re_q;
                            if q.shutdown {
                                return;
                            }
                            if let Some(ready) = q.pop_ready_job(worker_idx, Instant::now()) {
                                break ready;
                            }
                        }
                        match shared.condvar.wait(q) {
                            Ok(next_q) => q = next_q,
                            Err(_) => return,
                        }
                    }
                }
            };

            let tiled_key_to_clear = match job_item {
                WorkerJob::Tiled(key, job) => {
                    shared.process_tiled_job(
                        key.clone(),
                        job.phys_w,
                        job.phys_h,
                        job.epoch,
                        &mut scratch,
                    );
                    Some(key)
                }
                WorkerJob::DirectGpu(key, epoch) => {
                    shared.process_direct_gpu_job(key, epoch, &mut scratch);
                    None
                }
                WorkerJob::Preview(key, epoch) => {
                    shared.process_preview_job(key, epoch);
                    None
                }
                WorkerJob::GifRefill(key, epoch) => {
                    shared.process_gif_refill_job(worker_idx, key, epoch, &mut scratch);
                    None
                }
            };

            if let Ok(mut q) = shared.queue.lock() {
                q.active_jobs = q.active_jobs.saturating_sub(1);
                if let Some(ref tk) = tiled_key_to_clear {
                    q.active_tiled_keys.remove(tk);
                }
                if q.is_idle() && !shared.has_inflight_decodes() {
                    shared.idle_condvar.notify_all();
                }
            }
        }
    }
}

impl Drop for MediaWorkerOwner {
    fn drop(&mut self) {
        if let Ok(mut q) = self.shared.queue.lock() {
            q.shutdown = true;
            q.clear_all();
        }
        self.shared.condvar.notify_all();
        self.shared.decode_condvar.notify_all();
        self.shared.idle_condvar.notify_all();
        if let Ok(mut jh_guard) = self.join_handles.lock() {
            let current_id = std::thread::current().id();
            for jh in jh_guard.drain(..) {
                if jh.thread().id() != current_id {
                    let _ = jh.join();
                }
            }
        }
        crate::player::purge_ephemeral_player_files();
    }
}

/// Toolkit-independent media residency authority owning zero-copy `Arc<[u8]>` pixel/byte buffers,
/// byte-weighted working-set eviction, `4`-frame streaming GIF rings, `(TabId, EphemeralMediaRole)`
/// scopes, and `PrivateTab` epoch-guarded teardown.
#[derive(Clone)]
pub struct MediaStore {
    owner: Arc<MediaWorkerOwner>,
    progressive_async: Arc<AtomicBool>,
    ephemeral_capture_scope: bool,
    animation_start: Instant,
}

impl std::fmt::Debug for MediaStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let stats = self.residency_stats();
        f.debug_struct("MediaStore")
            .field("preview_count", &stats.preview_count)
            .field("preview_bytes", &stats.preview_bytes)
            .field("tiled_render_count", &stats.tiled_render_count)
            .field("total_full_res_bytes", &stats.total_full_res_bytes)
            .field("streaming_gif_count", &stats.streaming_gif_count)
            .field("ephemeral_entry_count", &stats.ephemeral_entry_count)
            .field("progressive_async", &self.is_progressive_async())
            .field("ephemeral_capture_scope", &self.ephemeral_capture_scope)
            .field("elapsed", &self.animation_start.elapsed())
            .finish()
    }
}

impl Default for MediaStore {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaStore {
    pub fn new() -> Self {
        Self::with_shared_private_bytes(Arc::new(RwLock::new(HashMap::new())))
    }

    pub fn with_shared_private_bytes(private_bytes: SharedPrivateBytes) -> Self {
        Self {
            owner: Arc::new(MediaWorkerOwner::new(private_bytes)),
            progressive_async: Arc::new(AtomicBool::new(false)),
            ephemeral_capture_scope: false,
            animation_start: Instant::now(),
        }
    }

    /// Lightweight clone sharing the worker, pixel caches, residency state, and GIF streams.
    pub fn shallow_static_clone(&self) -> Self {
        Self {
            owner: Arc::clone(&self.owner),
            progressive_async: Arc::clone(&self.progressive_async),
            ephemeral_capture_scope: self.ephemeral_capture_scope,
            animation_start: self.animation_start,
        }
    }

    pub fn is_progressive_async(&self) -> bool {
        self.progressive_async.load(Ordering::Acquire)
    }

    pub fn set_progressive_async(&self, enabled: bool) {
        self.progressive_async.store(enabled, Ordering::Release);
    }

    pub fn is_ephemeral_capture_scope(&self) -> bool {
        self.ephemeral_capture_scope
    }

    /// Returns a synchronous capture-scoped handle that reads already-warm entries without
    /// promoting newly decoded offscreen screenshot buffers into the live window's residency pool.
    pub fn without_progressive_async(&self) -> Self {
        let mut cloned = self.shallow_static_clone();
        cloned.progressive_async = Arc::new(AtomicBool::new(false));
        cloned.ephemeral_capture_scope = true;
        cloned
    }

    pub fn completion_notify(&self) -> Arc<tokio::sync::Notify> {
        Arc::clone(&self.owner.shared.completion_notify)
    }

    pub fn wait_for_background_idle(&self, timeout: Duration) -> bool {
        let s = &self.owner.shared;
        let has_worker = self
            .owner
            .join_handles
            .lock()
            .ok()
            .is_some_and(|g| !g.is_empty());
        if !has_worker && !s.has_inflight_decodes() {
            return true;
        }
        let deadline = Instant::now() + timeout;
        let Ok(mut q) = s.queue.lock() else {
            return false;
        };
        while (!q.is_idle() || s.has_inflight_decodes()) && !q.shutdown {
            let now = Instant::now();
            let Some(remaining) = deadline.checked_duration_since(now) else {
                return false;
            };
            match s.idle_condvar.wait_timeout(q, remaining) {
                Ok((next_q, timeout_res)) => {
                    q = next_q;
                    if timeout_res.timed_out() && (!q.is_idle() || s.has_inflight_decodes()) {
                        return false;
                    }
                }
                Err(_) => return false,
            }
        }
        true
    }

    #[cfg(test)]
    pub fn worker_thread_names(&self) -> Vec<String> {
        self.owner
            .join_handles
            .lock()
            .ok()
            .map(|g| {
                g.iter()
                    .map(|jh| jh.thread().name().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default()
    }

    // --- Residency Policy, Pinning, & Eviction Drain ---

    pub fn residency_config(&self) -> MediaResidencyConfig {
        self.owner
            .shared
            .residency
            .lock()
            .ok()
            .map(|r| r.config)
            .unwrap_or_default()
    }

    pub fn set_residency_config(&self, config: MediaResidencyConfig) {
        let evicted_origs = if let Ok(mut res) = self.owner.shared.residency.lock() {
            res.config = config;
            res.enforce_budgets()
        } else {
            Vec::new()
        };
        self.owner.shared.apply_evicted_ephemeral_originals(evicted_origs);
    }

    pub fn set_active_tabs(&self, active_tabs: HashSet<TabId>) {
        let evicted_origs = if let Ok(mut res) = self.owner.shared.residency.lock() {
            if res.active_tabs == active_tabs {
                return;
            }
            res.active_tabs = active_tabs;
            res.enforce_budgets()
        } else {
            Vec::new()
        };
        self.owner.shared.apply_evicted_ephemeral_originals(evicted_origs);
    }

    /// Marks `key` as actively rendered in expanded mode during the current UI frame, recording
    /// its approximate GPU/mipmap footprint when rendered directly by a toolkit loader.
    pub fn mark_expanded_visible(
        &self,
        tab_id: Option<TabId>,
        key: &MediaKey,
        natural_dims: Option<(u32, u32)>,
    ) {
        if self.ephemeral_capture_scope {
            return;
        }
        if let Ok(mut res) = self.owner.shared.residency.lock() {
            res.frame_tracking_active = true;
            if let Some(sid) = res.active_surface_id {
                res.surface_visible_keys
                    .entry(sid)
                    .or_default()
                    .insert(key.clone());
            } else {
                res.viewport_visible_this_frame.insert(key.clone());
            }
            res.pinned_keys.insert(key.clone());
            let effective_tab_id = tab_id.or_else(|| {
                if res.active_tabs.len() == 1 {
                    res.active_tabs.iter().next().copied()
                } else {
                    None
                }
            });
            if let Some(tid) = effective_tab_id {
                res.tab_expanded_keys
                    .entry(tid)
                    .or_default()
                    .insert(key.clone());
            }
            let est_gpu_bytes = natural_dims.map_or(0, |(w, h)| {
                let base = (w as usize).saturating_mul(h as usize).saturating_mul(4);
                base.saturating_add(base / 3)
            });
            let rec = res.touch_record(key);
            if est_gpu_bytes > rec.gpu_texture_bytes {
                rec.gpu_texture_bytes = est_gpu_bytes;
            }
        }
    }

    /// Explicitly registers `key` as expanded on `tab_id` (supporting `MediaPinScope::ActiveTabExpanded`).
    pub fn pin_tab_expanded(&self, tab_id: TabId, key: &MediaKey) {
        if self.ephemeral_capture_scope {
            return;
        }
        if let Ok(mut res) = self.owner.shared.residency.lock() {
            res.pinned_keys.insert(key.clone());
            res.tab_expanded_keys
                .entry(tab_id)
                .or_default()
                .insert(key.clone());
            let _ = res.touch_record(key);
        }
    }

    /// Records the decoded GPU texture footprint for `key` (e.g. `DirectGpu` uploads) and enforces
    /// [`MediaResidencyPolicy`].
    pub fn record_gpu_texture_bytes(&self, key: &MediaKey, width: u32, height: u32) {
        if self.ephemeral_capture_scope {
            return;
        }
        let est_gpu_bytes = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        let evicted_origs = if let Ok(mut res) = self.owner.shared.residency.lock() {
            let rec = res.touch_record(key);
            if est_gpu_bytes > rec.gpu_texture_bytes {
                rec.gpu_texture_bytes = est_gpu_bytes;
            }
            res.enforce_budgets()
        } else {
            Vec::new()
        };
        self.owner.shared.apply_evicted_ephemeral_originals(evicted_origs);
    }

    /// Reconciles the exact set of expanded media keys on `tab_id`, pinning newly expanded items
    /// and immediately demoting any keys that were collapsed since the previous sync.
    pub fn sync_tab_expanded_keys(&self, tab_id: TabId, expanded_keys: HashSet<MediaKey>) {
        if self.ephemeral_capture_scope {
            return;
        }
        let evicted_origs = if let Ok(mut res) = self.owner.shared.residency.lock() {
            if let Some(prev_keys) = res.tab_expanded_keys.remove(&tab_id) {
                for old_key in prev_keys {
                    if !expanded_keys.contains(&old_key) {
                        res.pinned_keys.remove(&old_key);
                        res.remove_tiled_pins_for_key(&old_key);
                        res.viewport_visible_this_frame.remove(&old_key);
                        for surf_set in res.surface_visible_keys.values_mut() {
                            surf_set.remove(&old_key);
                        }
                        if res.gif_streams.remove(&old_key).is_some() {
                            let fb_gif = res.gifs.get(&old_key).map_or(0, GifAnimation::byte_len);
                            if let Some(rec) = res.records.get_mut(&old_key) {
                                rec.gif_bytes = fb_gif;
                            }
                            res.prune_empty_record(&old_key);
                            res.evicted_keys.insert(old_key);
                        }
                    }
                }
            }
            if !expanded_keys.is_empty() {
                for key in &expanded_keys {
                    res.pinned_keys.insert(key.clone());
                    let _ = res.touch_record(key);
                }
                res.tab_expanded_keys.insert(tab_id, expanded_keys);
            }
            res.enforce_budgets()
        } else {
            Vec::new()
        };
        self.owner.shared.apply_evicted_ephemeral_originals(evicted_origs);
    }

    /// Demotes `key` out of the active expanded set upon user collapse (`e` / `Escape` / click),
    /// immediately enforcing [`MediaResidencyPolicy`] (`WarmLru` vs `EvictOnCollapse`).
    pub fn notify_media_collapsed(&self, tab_id: Option<TabId>, key: &MediaKey) {
        let evicted_origs = if let Ok(mut res) = self.owner.shared.residency.lock() {
            res.pinned_keys.remove(key);
            res.remove_tiled_pins_for_key(key);
            res.viewport_visible_this_frame.remove(key);
            for surf_set in res.surface_visible_keys.values_mut() {
                surf_set.remove(key);
            }
            if let Some(tid) = tab_id {
                if let Some(set) = res.tab_expanded_keys.get_mut(&tid) {
                    set.remove(key);
                    if set.is_empty() {
                        res.tab_expanded_keys.remove(&tid);
                    }
                }
            } else {
                for set in res.tab_expanded_keys.values_mut() {
                    set.remove(key);
                }
                res.tab_expanded_keys.retain(|_, s| !s.is_empty());
            }
            if res.gif_streams.remove(key).is_some() {
                let fallback_gif_bytes = res.gifs.get(key).map_or(0, GifAnimation::byte_len);
                if let Some(rec) = res.records.get_mut(key) {
                    rec.gif_bytes = fallback_gif_bytes;
                }
                res.prune_empty_record(key);
                res.evicted_keys.insert(key.clone());
            }
            res.enforce_budgets()
        } else {
            Vec::new()
        };
        self.owner.shared.apply_evicted_ephemeral_originals(evicted_origs);
    }

    /// Clears all expanded-media pins associated with `tab_id` and enforces residency budgets.
    pub fn demote_tab_expanded(&self, tab_id: TabId) {
        self.sync_tab_expanded_keys(tab_id, HashSet::new());
    }

    /// Begins recording visible expanded media for window/surface `surface_id`.
    pub fn begin_surface_pass(&self, surface_id: u64) {
        if self.ephemeral_capture_scope {
            return;
        }
        if let Ok(mut res) = self.owner.shared.residency.lock() {
            res.frame_tracking_active = true;
            res.active_surface_id = Some(surface_id);
            res.surface_visible_keys.insert(surface_id, HashSet::new());
            res.surface_tiled_keys.insert(surface_id, HashSet::new());
        }
    }

    fn finish_surface_pass_internal(&self, clear_surface_id: Option<u64>) {
        if self.ephemeral_capture_scope {
            return;
        }
        let evicted_origs = if let Ok(mut res) = self.owner.shared.residency.lock() {
            res.frame_tracking_active = true;
            match clear_surface_id {
                Some(sid) if res.active_surface_id == Some(sid) => {
                    res.active_surface_id = None;
                }
                None => {
                    res.active_surface_id = None;
                }
                _ => {}
            }
            let mut union_visible = std::mem::take(&mut res.viewport_visible_this_frame);
            for surf_set in res.surface_visible_keys.values() {
                union_visible.extend(surf_set.iter().cloned());
            }
            res.pinned_keys = union_visible;
            res.refresh_pinned_tiled_keys(true);
            let origs = res.enforce_budgets();
            res.trim_transient_sources_after_frame();
            origs
        } else {
            Vec::new()
        };
        self.owner.shared.apply_evicted_ephemeral_originals(evicted_origs);
    }

    /// Completes the render pass for `surface_id`, recomputing `pinned_keys` as the union across
    /// all open window surfaces and enforcing [`MediaResidencyPolicy`].
    pub fn finish_surface_pass(&self, surface_id: u64) {
        self.finish_surface_pass_internal(Some(surface_id));
    }

    /// Removes a closed window surface's visible expanded media pins and enforces residency budgets.
    pub fn remove_surface_pass(&self, surface_id: u64) {
        let evicted_origs = if let Ok(mut res) = self.owner.shared.residency.lock() {
            if res.active_surface_id == Some(surface_id) {
                res.active_surface_id = None;
            }
            let removed_tiled = res.surface_tiled_keys.remove(&surface_id).is_some();
            if res.surface_visible_keys.remove(&surface_id).is_some() || removed_tiled {
                let mut union_visible = res.viewport_visible_this_frame.clone();
                for surf_set in res.surface_visible_keys.values() {
                    union_visible.extend(surf_set.iter().cloned());
                }
                res.pinned_keys = union_visible;
                res.refresh_pinned_tiled_keys(false);
                res.enforce_budgets()
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        self.owner.shared.apply_evicted_ephemeral_originals(evicted_origs);
    }

    /// Completes the current UI render frame's residency sweep, promoting this frame's visible
    /// expanded media into the active pinned set, demoting newly off-screen or collapsed entries,
    /// trimming transient decode sources, and enforcing `MediaResidencyPolicy`.
    pub fn finish_residency_frame(&self) {
        self.finish_surface_pass_internal(None);
    }

    /// Drains all `MediaKey`s evicted since the previous drain so the active toolkit frontend
    /// (`MediaCache` or `ctx.forget_image`) drops GPU textures and loader entries in lockstep.
    pub fn drain_evicted_keys(&self) -> HashSet<MediaKey> {
        self.owner
            .shared
            .residency
            .lock()
            .ok()
            .map(|mut r| std::mem::take(&mut r.evicted_keys))
            .unwrap_or_default()
    }

    /// Drops all cached decoded previews, physical tiles, transient decode sources, GIF frames,
    /// GPU texture leases, and collapsed/inactive unpinned public `FullOriginal` bytes while
    /// preserving `PrivateTab` source bytes, currently active expanded `FullOriginal` source bytes,
    /// and on-disk archives.
    pub fn purge_cached_media(&self) -> HashSet<MediaKey> {
        let s = &self.owner.shared;
        let mut evicted_set = HashSet::new();
        let mut origs_to_drop = Vec::new();
        if let Ok(mut res) = s.residency.lock() {
            let active_expanded: HashSet<MediaKey> = res
                .active_tabs
                .iter()
                .filter_map(|tid| res.tab_expanded_keys.get(tid))
                .flatten()
                .cloned()
                .collect();
            for k in res.preview_lru.entries.keys() {
                evicted_set.insert(k.clone());
            }
            for (k, _, _) in res.tiled_renders.keys() {
                evicted_set.insert(k.clone());
            }
            for k in res.gifs.keys() {
                evicted_set.insert(k.clone());
            }
            for k in res.gif_streams.keys() {
                evicted_set.insert(k.clone());
            }
            let mut retained_active_origs: Vec<(MediaKey, usize)> = Vec::new();
            for (k, rec) in &res.records {
                evicted_set.insert(k.clone());
                if rec.ephemeral_orig_bytes > 0 {
                    if active_expanded.contains(k) {
                        retained_active_origs.push((k.clone(), rec.ephemeral_orig_bytes));
                    } else if let Some(ephem) = k.as_ephemeral_key() {
                        origs_to_drop.push(ephem.to_string());
                    }
                }
            }
            res.preview_lru.clear();
            res.tiled_renders.clear();
            res.transient_sources.clear();
            res.gifs.clear();
            res.private_gif_keys.clear();
            res.gif_streams.clear();
            res.records.clear();
            res.order.clear();
            res.pinned_keys.clear();
            res.pinned_tiled_keys.clear();
            res.surface_tiled_keys.clear();
            res.viewport_visible_this_frame.clear();
            res.viewport_tiled_this_frame.clear();
            for (k, orig_bytes) in retained_active_origs {
                res.pinned_keys.insert(k.clone());
                let rec = res.touch_record(&k);
                rec.ephemeral_orig_bytes = orig_bytes;
            }
            res.evicted_keys.extend(evicted_set.iter().cloned());
        }
        if let Ok(mut pending) = s.pending_gpu_decodes.lock() {
            pending.clear();
        }
        if let Ok(mut q) = s.queue.lock() {
            q.clear_all();
        }
        s.apply_evicted_ephemeral_originals(origs_to_drop);
        evicted_set
    }

    pub fn residency_stats(&self) -> MediaResidencyStats {
        let s = &self.owner.shared;
        let (ephemeral_entry_count, ephemeral_bytes) = s
            .private_bytes
            .read()
            .ok()
            .map(|g| {
                let bytes = g.values().fold(0usize, |acc, b| acc.saturating_add(b.len()));
                (g.len(), bytes)
            })
            .unwrap_or((0, 0));

        let Ok(res) = s.residency.lock() else {
            return MediaResidencyStats {
                ephemeral_entry_count,
                ephemeral_bytes,
                ..Default::default()
            };
        };
        let mut pinned_full_res_count = 0usize;
        let mut warm_unpinned_count = 0usize;
        let mut warm_unpinned_bytes = 0usize;
        let mut total_full_res_bytes = 0usize;
        for (k, rec) in &res.records {
            let b = rec.effective_bytes();
            total_full_res_bytes = total_full_res_bytes.saturating_add(b);
            if res.is_key_pinned(k) {
                pinned_full_res_count = pinned_full_res_count.saturating_add(1);
            } else {
                warm_unpinned_count = warm_unpinned_count.saturating_add(1);
                warm_unpinned_bytes = warm_unpinned_bytes.saturating_add(b);
            }
        }
        let streaming_gif_frames_buffered = res
            .gif_streams
            .values()
            .fold(0usize, |acc, st| acc.saturating_add(st.buffered_frames()));

        MediaResidencyStats {
            preview_count: res.preview_lru.entries.len(),
            preview_bytes: res.preview_lru.total_bytes,
            pinned_full_res_count,
            warm_unpinned_count,
            warm_unpinned_bytes,
            total_full_res_bytes,
            tiled_render_count: res.tiled_renders.len(),
            transient_source_count: res.transient_sources.len(),
            streaming_gif_count: res.gif_streams.len(),
            streaming_gif_frames_buffered,
            ephemeral_entry_count,
            ephemeral_bytes,
        }
    }

    // --- Ephemeral & Private Media Scopes ---

    pub fn private_bytes(&self) -> &SharedPrivateBytes {
        &self.owner.shared.private_bytes
    }

    pub fn animation_start(&self) -> Instant {
        self.animation_start
    }

    pub fn elapsed(&self) -> Duration {
        self.animation_start.elapsed()
    }

    pub fn current_epoch_for(&self, key: &MediaKey) -> Option<MediaCacheEpoch> {
        let s = &self.owner.shared;
        let ep = s.epochs.read().ok()?;
        (!key.is_ephemeral() || s.has_private_bytes(key)).then(|| ep.snapshot(key))
    }

    pub fn is_epoch_valid(&self, key: &MediaKey, expected: MediaCacheEpoch) -> bool {
        let s = &self.owner.shared;
        let Ok(ep) = s.epochs.read() else {
            return false;
        };
        s.is_epoch_valid_under_lock(&ep, key, expected)
    }

    /// Registers a tab-scoped RAM media payload (`Thumbnail` vs `FullOriginal`, `PrivateTab` vs
    /// unpinned public tab) with zero-copy `Arc<[u8]>` storage.
    pub fn store_ephemeral_bytes(
        &self,
        tab_id: TabId,
        role: EphemeralMediaRole,
        is_private: bool,
        key: &MediaKey,
        bytes: impl Into<Arc<[u8]>>,
    ) {
        self.store_ephemeral_internal(Some(tab_id), role, is_private, key, bytes.into());
    }

    pub fn store_private_bytes(&self, key: &MediaKey, bytes: impl Into<Arc<[u8]>>) {
        self.store_ephemeral_internal(
            None,
            EphemeralMediaRole::Thumbnail,
            true,
            key,
            bytes.into(),
        );
    }

    /// Removes a single ephemeral payload (e.g. a transient `lightbox:` original) from
    /// `ephemeral_scopes`, `private_bytes`, and all decoded caches.
    pub fn remove_private_bytes(&self, key: &MediaKey) {
        if let Some(ephem_key) = key.as_ephemeral_key() {
            if let Ok(mut scopes) = self.owner.shared.ephemeral_scopes.write() {
                scopes.remove_key(ephem_key);
            }
            let _ = self.purge_ephemeral_key_list(vec![ephem_key.to_string()]);
        }
    }

    fn store_ephemeral_internal(
        &self,
        tab_id: Option<TabId>,
        role: EphemeralMediaRole,
        is_private: bool,
        key: &MediaKey,
        shared_bytes: Arc<[u8]>,
    ) {
        let Some(ephemeral_key) = key.as_ephemeral_key() else {
            return;
        };
        let byte_len = shared_bytes.len();
        let s = &self.owner.shared;
        let mut evicted_origs = Vec::new();
        if let Ok(mut ep) = s.epochs.write() {
            ep.bump_key(key);
            let mut had_existing = false;
            if let Ok(mut guard) = s.private_bytes.write() {
                had_existing = guard.insert(ephemeral_key.to_string(), shared_bytes).is_some();
            }
            if let Ok(mut scopes) = s.ephemeral_scopes.write() {
                scopes.register(
                    ephemeral_key.to_string(),
                    EphemeralEntryMeta {
                        tab_id,
                        role,
                        is_private,
                    },
                );
            }
            s.evict_key_caches_under_epoch_write(key, had_existing);
            if had_existing && let Ok(mut res) = s.residency.lock() {
                res.evicted_keys.insert(key.clone());
            }
            if !is_private
                && role == EphemeralMediaRole::FullOriginal
                && let Ok(mut res) = s.residency.lock()
            {
                if let Some(tid) = tab_id {
                    res.pinned_keys.insert(key.clone());
                    res.tab_expanded_keys
                        .entry(tid)
                        .or_default()
                        .insert(key.clone());
                }
                let rec = res.touch_record(key);
                rec.ephemeral_orig_bytes = byte_len;
                evicted_origs = res.enforce_budgets();
            }
        }
        s.apply_evicted_ephemeral_originals(evicted_origs);
    }

    /// Purges all ephemeral media payloads (`Thumbnail` and `FullOriginal`, private or unpinned)
    /// owned by `tab_id` in O(1), returning the evicted [`MediaKey`] set.
    pub fn purge_tab_ephemeral(&self, tab_id: TabId) -> HashSet<MediaKey> {
        let s = &self.owner.shared;
        let ephem_keys = s
            .ephemeral_scopes
            .write()
            .ok()
            .map(|mut sc| sc.take_tab_keys(tab_id))
            .unwrap_or_default();
        self.demote_tab_expanded(tab_id);
        self.purge_ephemeral_key_list(ephem_keys)
    }

    /// Purges only `FullOriginal` ephemeral payloads owned by `tab_id` (used when stashing a
    /// non-private tab into Undo Close Tab history so multi-megabyte originals free immediately
    /// while compact thumbnails remain available for undo).
    pub fn purge_tab_ephemeral_originals(&self, tab_id: TabId) -> HashSet<MediaKey> {
        let s = &self.owner.shared;
        let ephem_keys = s
            .ephemeral_scopes
            .write()
            .ok()
            .map(|mut sc| sc.take_tab_original_keys(tab_id))
            .unwrap_or_default();
        self.demote_tab_expanded(tab_id);
        self.purge_ephemeral_key_list(ephem_keys)
    }

    /// Purges ephemeral media owned by tabs that are neither live nor retained in closed-tab undo history.
    pub fn prune_closed_ephemeral_tabs(&self, keep_tabs: &HashSet<TabId>) -> HashSet<MediaKey> {
        let s = &self.owner.shared;
        let ephem_keys = s
            .ephemeral_scopes
            .write()
            .ok()
            .map(|mut sc| sc.retain_tabs(keep_tabs))
            .unwrap_or_default();
        self.purge_ephemeral_key_list(ephem_keys)
    }

    fn purge_ephemeral_key_list(&self, ephem_keys: Vec<String>) -> HashSet<MediaKey> {
        if ephem_keys.is_empty() {
            return HashSet::new();
        }
        let s = &self.owner.shared;
        let mut out = HashSet::with_capacity(ephem_keys.len());
        if let Ok(mut ep) = s.epochs.write() {
            if let Ok(mut pbytes) = s.private_bytes.write() {
                for k in &ephem_keys {
                    pbytes.remove(k);
                }
            }
            for k in ephem_keys {
                let mk = MediaKey::Ephemeral(k);
                ep.bump_key(&mk);
                s.evict_key_caches_under_epoch_write(&mk, true);
                out.insert(mk);
            }
        }
        out
    }

    pub fn get_private_bytes(&self, key: &MediaKey) -> Option<Arc<[u8]>> {
        let ephemeral_key = key.as_ephemeral_key()?;
        self.owner
            .shared
            .private_bytes
            .read()
            .ok()?
            .get(ephemeral_key)
            .cloned()
    }

    pub fn has_private_bytes(&self, key: &MediaKey) -> bool {
        self.owner.shared.has_private_bytes(key)
    }

    /// Returns `true` if `key` is currently resident and readable (`path.is_file()` for disk keys,
    /// or RAM bytes present in `private_bytes` for ephemeral keys).
    pub fn is_key_resident(&self, key: &MediaKey) -> bool {
        match key {
            MediaKey::Disk(path) => path.is_file(),
            MediaKey::Ephemeral(_) => self.has_private_bytes(key),
        }
    }

    pub fn invalidate_key(&self, key: impl Into<MediaKey>) {
        let key = key.into();
        let s = &self.owner.shared;
        if let Ok(mut ep) = s.epochs.write() {
            ep.bump_key(&key);
            s.evict_key_caches_under_epoch_write(&key, true);
        }
    }

    pub fn invalidate_handle(&self, key: impl Into<MediaKey>) {
        self.invalidate_key(key);
    }

    // --- Header Probing & Preview Buffers ---

    fn cache_probed_dimensions(
        &self,
        key: &MediaKey,
        dims: (u32, u32),
        expected_epoch: MediaCacheEpoch,
    ) -> bool {
        if dims.0 == 0 || dims.1 == 0 {
            return false;
        }
        let s = &self.owner.shared;
        let Ok(ep) = s.epochs.read() else {
            return false;
        };
        if !s.is_epoch_valid_under_lock(&ep, key, expected_epoch) {
            return false;
        }
        if !self.ephemeral_capture_scope
            && let Ok(mut guard) = s.full_dimensions.write()
        {
            if guard.len() >= MAX_DIMENSION_CACHE_ENTRIES {
                guard.clear();
            }
            guard.insert(key.clone(), dims);
        }
        true
    }

    fn probe_header_dimensions(&self, key: &MediaKey) -> Option<(u32, u32)> {
        let s = &self.owner.shared;
        let epoch = {
            let ep = s.epochs.read().ok()?;
            if key.is_ephemeral() && !s.has_private_bytes(key) {
                return None;
            }
            if let Ok(guard) = s.full_dimensions.read()
                && let Some(&dims) = guard.get(key)
            {
                return (dims.0 > 1 || dims.1 > 1).then_some(dims);
            }
            ep.snapshot(key)
        };
        if let Ok(res) = s.residency.lock()
            && let Some((_, _, img)) = res.transient_sources.iter().find(|(k, _, _)| k == key)
        {
            let dims = (img.width(), img.height());
            drop(res);
            if !self.cache_probed_dimensions(key, dims, epoch) {
                return None;
            }
            return (dims.0 > 1 || dims.1 > 1).then_some(dims);
        }

        let probed = match key {
            MediaKey::Disk(path) => {
                if let Some(dims) = image::ImageReader::open(path)
                    .ok()
                    .and_then(|r| r.with_guessed_format().ok())
                    .and_then(|r| r.into_dimensions().ok())
                {
                    Some(dims)
                } else {
                    s.decode_or_get_full_image(key, epoch, !self.ephemeral_capture_scope, None)
                        .map(|img| (img.width(), img.height()))
                }
            }
            MediaKey::Ephemeral(_) => {
                let bytes = self.get_private_bytes(key)?;
                if let Some(dims) = image::ImageReader::new(Cursor::new(bytes.as_ref()))
                    .with_guessed_format()
                    .ok()
                    .and_then(|r| r.into_dimensions().ok())
                {
                    Some(dims)
                } else {
                    s.decode_or_get_full_image(key, epoch, !self.ephemeral_capture_scope, None)
                        .map(|img| (img.width(), img.height()))
                }
            }
        }?;

        if !self.cache_probed_dimensions(key, probed, epoch) {
            return None;
        }
        (probed.0 > 1 || probed.1 > 1).then_some(probed)
    }

    pub fn resolve_full_dimensions(&self, key: impl Into<MediaKey>) -> Option<(u32, u32)> {
        let key = key.into();
        self.probe_header_dimensions(&key)
    }

    /// Resolves pixel dimensions for a [`scry_core::StreamMediaTileSpec`], preferring its declared
    /// `natural_dims` and falling back to header-probed full or thumbnail media dimensions.
    pub fn resolve_stream_media_tile_dims<M>(
        &self,
        tile: &scry_core::StreamMediaTileSpec<M>,
    ) -> Option<(u32, u32)> {
        if let Some(dims) = tile.natural_dims.filter(|&(w, h)| w > 0 && h > 0) {
            return Some(dims);
        }
        if let Some(ref fk) = tile.full_media
            && let Some(dims) = self.resolve_full_dimensions(fk)
        {
            return Some(dims);
        }
        if let Some(ref tk) = tile.thumbnail
            && let Some(dims) = self.resolve_full_dimensions(tk)
        {
            return Some(dims);
        }
        None
    }

    pub fn is_media_available(&self, key: impl Into<MediaKey>) -> bool {
        let key = key.into();
        if self.peek_preview_buffer(&key).is_some() {
            return true;
        }
        self.probe_header_dimensions(&key).is_some()
    }

    pub fn peek_preview_buffer(
        &self,
        key: &MediaKey,
    ) -> Option<(MediaCacheEpoch, DecodedRgbaBuffer)> {
        let s = &self.owner.shared;
        let ep = s.epochs.read().ok()?;
        if key.is_ephemeral() && !s.has_private_bytes(key) {
            return None;
        }
        let epoch = ep.snapshot(key);
        let mut res = s.residency.lock().ok()?;
        let existing = if self.ephemeral_capture_scope {
            res.preview_lru.entries.get(key).map(|(b, _)| b.clone())?
        } else {
            res.preview_lru.peek_and_touch(key)?
        };
        (existing.width > 1 || existing.height > 1).then_some((epoch, existing))
    }

    pub fn resolve_preview_buffer_with_epoch(
        &self,
        key: &MediaKey,
    ) -> Option<(MediaCacheEpoch, DecodedRgbaBuffer)> {
        if let Some(existing) = self.peek_preview_buffer(key) {
            return Some(existing);
        }
        let epoch = self.current_epoch_for(key)?;
        let decoded = match key {
            MediaKey::Ephemeral(_) => self
                .get_private_bytes(key)
                .and_then(|bytes| load_capped_rgba_from_bytes(&bytes)),
            MediaKey::Disk(path) => try_load_capped_rgba_from_path(path),
        }?;

        let s = &self.owner.shared;
        let ep = s.epochs.read().ok()?;
        if !s.is_epoch_valid_under_lock(&ep, key, epoch) {
            return None;
        }
        if !self.ephemeral_capture_scope
            && let Ok(mut res) = s.residency.lock()
        {
            let budget = res.config.thumbnail_budget_bytes;
            let ev = res.preview_lru.insert(key.clone(), decoded.clone(), budget);
            for pk in ev {
                if !res.is_key_pinned(&pk) {
                    res.evicted_keys.insert(pk);
                }
            }
        }
        Some((epoch, decoded))
    }

    pub fn resolve_preview_buffer(&self, key: impl Into<MediaKey>) -> Option<DecodedRgbaBuffer> {
        let key = key.into();
        self.resolve_preview_buffer_with_epoch(&key).map(|(_, b)| b)
    }

    // --- Full-Resolution & Tiled Renders ---

    pub fn resolve_full_image_with_epoch(
        &self,
        key: &MediaKey,
    ) -> Option<(MediaCacheEpoch, Arc<image::RgbaImage>)> {
        let epoch = self.current_epoch_for(key)?;
        let img = self.owner.shared.decode_or_get_full_image(
            key,
            epoch,
            !self.ephemeral_capture_scope,
            None,
        )?;
        Some((epoch, img))
    }

    pub fn enqueue_preview_decode(&self, key: MediaKey) {
        if self.ephemeral_capture_scope || self.peek_preview_buffer(&key).is_some() {
            return;
        }
        let Some(epoch) = self.current_epoch_for(&key) else {
            return;
        };
        self.owner.ensure_spawned();
        if let Ok(mut q) = self.owner.shared.queue.lock()
            && !q.shutdown
        {
            q.enqueue_preview(key, epoch);
            self.owner.shared.condvar.notify_one();
        }
    }

    pub fn enqueue_direct_gpu_decode(&self, key: MediaKey) {
        if self.ephemeral_capture_scope {
            return;
        }
        let Some(epoch) = self.current_epoch_for(&key) else {
            return;
        };
        if self
            .owner
            .shared
            .pending_gpu_decodes
            .lock()
            .ok()
            .is_some_and(|g| g.iter().any(|(k, ep, _)| k == &key && *ep == epoch))
        {
            return;
        }
        self.owner.ensure_spawned();
        if let Ok(mut q) = self.owner.shared.queue.lock()
            && !q.shutdown
        {
            q.enqueue_direct_gpu(key, epoch);
            self.owner.shared.condvar.notify_one();
        }
    }

    pub fn drain_pending_gpu_decodes(
        &self,
    ) -> Vec<(MediaKey, MediaCacheEpoch, Arc<image::RgbaImage>)> {
        self.owner
            .shared
            .pending_gpu_decodes
            .lock()
            .ok()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default()
    }

    pub fn resolve_tiled_rgba_with_epoch(
        &self,
        key: &MediaKey,
        target_physical_w: u32,
        target_physical_h: u32,
    ) -> Option<(MediaCacheEpoch, Arc<TiledRgbaImage>)> {
        let s = &self.owner.shared;
        let phys_w = target_physical_w.max(1);
        let phys_h = target_physical_h.max(1);
        let cache_key = (key.clone(), phys_w, phys_h);
        let epoch = {
            let ep = s.epochs.read().ok()?;
            if key.is_ephemeral() && !s.has_private_bytes(key) {
                return None;
            }
            let snap = ep.snapshot(key);
            if let Ok(mut res) = s.residency.lock() {
                if !self.ephemeral_capture_scope {
                    res.note_tiled_key_in_active_surface(cache_key.clone());
                }
                if let Some(existing) = res.tiled_renders.get(&cache_key).cloned() {
                    if !self.ephemeral_capture_scope {
                        let _ = res.touch_record(key);
                    }
                    return Some((snap, existing));
                }
            }
            snap
        };

        let src =
            s.decode_or_get_full_image(key, epoch, !self.ephemeral_capture_scope, None)?;
        // Never CPU-upscale above source natural pixels (prevents RAM blowup at >100% zoom or HiDPI).
        let eff_w = phys_w.min(src.width().max(1));
        let eff_h = phys_h.min(src.height().max(1));
        let tiled = if src.width() == eff_w && src.height() == eff_h {
            slice_rgba_into_sync_tiles(&src)
        } else {
            let resampled = image::imageops::resize(
                &*src,
                eff_w,
                eff_h,
                image::imageops::FilterType::Lanczos3,
            );
            slice_rgba_into_sync_tiles(&resampled)
        };
        let shared = Arc::new(tiled);
        let ep = s.epochs.read().ok()?;
        if !s.is_epoch_valid_under_lock(&ep, key, epoch) {
            return None;
        }
        if !self.ephemeral_capture_scope {
            let evicted_origs = if let Ok(mut res) = s.residency.lock() {
                res.insert_tiled_render(key.clone(), phys_w, phys_h, Arc::clone(&shared));
                res.enforce_budgets()
            } else {
                Vec::new()
            };
            drop(ep);
            s.apply_evicted_ephemeral_originals(evicted_origs);
        }
        Some((epoch, shared))
    }

    pub fn resolve_tiled_rgba(
        &self,
        key: impl Into<MediaKey>,
        target_physical_w: u32,
        target_physical_h: u32,
    ) -> Option<Arc<TiledRgbaImage>> {
        let key = key.into();
        self.resolve_tiled_rgba_with_epoch(&key, target_physical_w, target_physical_h)
            .map(|(_, t)| t)
    }

    pub fn peek_or_enqueue_tiled_rgba_with_epoch(
        &self,
        key: &MediaKey,
        target_physical_w: u32,
        target_physical_h: u32,
    ) -> Option<(MediaCacheEpoch, Arc<TiledRgbaImage>)> {
        let s = &self.owner.shared;
        let phys_w = target_physical_w.max(1);
        let phys_h = target_physical_h.max(1);
        let cache_key = (key.clone(), phys_w, phys_h);
        let (epoch, has_prior_tiled, active_sizes_for_key) = {
            let ep = s.epochs.read().ok()?;
            if key.is_ephemeral() && !s.has_private_bytes(key) {
                return None;
            }
            let snap = ep.snapshot(key);
            let (prior, active_sizes) = if let Ok(mut res) = s.residency.lock() {
                if !self.ephemeral_capture_scope {
                    res.note_tiled_key_in_active_surface(cache_key.clone());
                }
                if let Some(existing) = res.tiled_renders.get(&cache_key).cloned() {
                    if !self.ephemeral_capture_scope {
                        let _ = res.touch_record(key);
                    }
                    return Some((snap, existing));
                }
                let prior = res.tiled_renders.keys().any(|(k, _, _)| k == key);
                let active_sizes = res.active_tiled_sizes_for(key);
                (prior, active_sizes)
            } else {
                (false, HashSet::new())
            };
            (snap, prior, active_sizes)
        };

        if self.ephemeral_capture_scope {
            return self.resolve_tiled_rgba_with_epoch(key, phys_w, phys_h);
        }

        self.owner.ensure_spawned();
        if let Ok(mut q) = self.owner.shared.queue.lock()
            && !q.shutdown
        {
            q.enqueue_tiled(
                key.clone(),
                phys_w,
                phys_h,
                epoch,
                has_prior_tiled,
                &active_sizes_for_key,
            );
            self.owner.shared.condvar.notify_one();
        }
        None
    }

    pub fn peek_or_enqueue_tiled_rgba(
        &self,
        key: impl Into<MediaKey>,
        target_physical_w: u32,
        target_physical_h: u32,
    ) -> Option<Arc<TiledRgbaImage>> {
        let key = key.into();
        self.peek_or_enqueue_tiled_rgba_with_epoch(&key, target_physical_w, target_physical_h)
            .map(|(_, t)| t)
    }

    pub fn note_tiled_size_visible(&self, key: &MediaKey, physical_w: u32, physical_h: u32) {
        if self.ephemeral_capture_scope {
            return;
        }
        let cache_key = (key.clone(), physical_w.max(1), physical_h.max(1));
        if let Ok(mut res) = self.owner.shared.residency.lock() {
            res.note_tiled_key_in_active_surface(cache_key);
        }
    }

    pub fn is_tiled_size_active(&self, key: &MediaKey, physical_w: u32, physical_h: u32) -> bool {
        let cache_key = (key.clone(), physical_w.max(1), physical_h.max(1));
        self.owner
            .shared
            .residency
            .lock()
            .ok()
            .is_some_and(|r| r.is_tiled_key_active(&cache_key))
    }

    pub fn has_cached_tiled_render(
        &self,
        key: &MediaKey,
        physical_w: u32,
        physical_h: u32,
    ) -> bool {
        let k = (key.clone(), physical_w.max(1), physical_h.max(1));
        self.owner
            .shared
            .residency
            .lock()
            .ok()
            .is_some_and(|r| r.tiled_renders.contains_key(&k))
    }

    pub fn cached_tiled_render_count_for(&self, key: &MediaKey) -> usize {
        self.owner
            .shared
            .residency
            .lock()
            .ok()
            .map(|r| r.tiled_renders.keys().filter(|(k, _, _)| k == key).count())
            .unwrap_or(0)
    }

    pub fn has_cached_full_media(&self, key: &MediaKey) -> bool {
        self.owner
            .shared
            .residency
            .lock()
            .ok()
            .is_some_and(|r| {
                r.tiled_renders.keys().any(|(k, _, _)| k == key)
                    || r.transient_sources.iter().any(|(k, _, _)| k == key)
            })
    }

    // --- Animated GIFs & 4-Frame Streaming GIF Ring ---

    /// Advances or initializes a bounded `4`-frame streaming GIF ring for `key`, returning
    /// `(frame_sequence_id, current_frame, remaining_frame_delay)` when ready.
    pub fn poll_gif_stream_frame(
        &self,
        tab_id: Option<TabId>,
        key: &MediaKey,
    ) -> Option<(u64, GifFrameRgba, Duration)> {
        let epoch = self.current_epoch_for(key)?;
        if !self.ephemeral_capture_scope {
            self.mark_expanded_visible(tab_id, key, None);
        }

        // Fast path: if an explicit `GifAnimation` was inserted (e.g. unit tests), serve from it.
        if let Ok(mut res) = self.owner.shared.residency.lock()
            && let Some(anim) = res.gifs.get(key).cloned()
        {
            let elapsed = self.elapsed();
            let idx = anim.frame_index_at(elapsed);
            let frame = anim.frames.get(idx)?.clone();
            let seq = (elapsed.as_millis() / 20) as u64 + (idx as u64);
            let delay = frame.delay;
            let _ = res.touch_record(key);
            return Some((seq, frame, delay));
        }

        if self.ephemeral_capture_scope {
            // Isolated single-frame decode for offscreen screenshots: never mutates live caches.
            let mut iter = self.owner.shared.open_gif_frames_iterator(key)?;
            let first = iter.next()?.ok()?;
            let decoded = decode_gif_frame(first);
            let delay = decoded.delay;
            return Some((1, decoded, delay));
        }

        let need_sync_prime = if !self.is_progressive_async() {
            self.owner
                .shared
                .residency
                .lock()
                .ok()
                .is_some_and(|res| {
                    !res.gif_streams
                        .get(key)
                        .is_some_and(|st| st.epoch == epoch && st.current_frame.is_some())
                })
        } else {
            false
        };

        let sync_primed = if need_sync_prime {
            let mut iter = self.owner.shared.open_gif_frames_iterator(key)?;
            let first_raw = iter.next()?.ok()?;
            let first = decode_gif_frame(first_raw);
            let mut ring = VecDeque::with_capacity(STREAMING_GIF_RING_FRAMES);
            let mut single_frame = false;
            match iter.next() {
                Some(Ok(second_raw)) => {
                    ring.push_back(decode_gif_frame(second_raw));
                    while ring.len() < STREAMING_GIF_RING_FRAMES {
                        if let Some(Ok(next_raw)) = iter.next() {
                            ring.push_back(decode_gif_frame(next_raw));
                        } else if let Some(mut wrapped) =
                            self.owner.shared.open_gif_frames_iterator(key)
                        {
                            if let Some(Ok(next_raw)) = wrapped.next() {
                                ring.push_back(decode_gif_frame(next_raw));
                                iter = wrapped;
                            } else {
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                }
                _ => {
                    single_frame = true;
                }
            }
            Some((first, ring, single_frame))
        } else {
            None
        };

        let mut enqueue_owner: Option<Option<usize>> = None;
        let out = {
            let Ok(mut res) = self.owner.shared.residency.lock() else {
                return None;
            };
            if key.is_ephemeral()
                && self
                    .owner
                    .shared
                    .ephemeral_scopes
                    .read()
                    .ok()
                    .is_none_or(|sc| {
                        key.as_ephemeral_key()
                            .and_then(|ek| sc.meta.get(ek))
                            .is_none_or(|m| m.is_private)
                    })
            {
                res.private_gif_keys.insert(key.clone());
            }
            let now = Instant::now();
            let st = res
                .gif_streams
                .entry(key.clone())
                .or_insert_with(|| StreamingGifState {
                    epoch,
                    current_seq: 0,
                    current_frame: None,
                    next_due: now,
                    ring: VecDeque::with_capacity(STREAMING_GIF_RING_FRAMES),
                    owner_worker: None,
                    refill_queued: false,
                    single_frame: false,
                });
            if st.epoch != epoch {
                *st = StreamingGifState {
                    epoch,
                    current_seq: 0,
                    current_frame: None,
                    next_due: now,
                    ring: VecDeque::with_capacity(STREAMING_GIF_RING_FRAMES),
                    owner_worker: None,
                    refill_queued: false,
                    single_frame: false,
                };
            }
            if st.current_frame.is_none()
                && let Some((first, ring, single_frame)) = sync_primed
            {
                st.next_due = now + first.delay;
                st.current_frame = Some(first);
                st.current_seq = 1;
                st.ring = ring;
                st.single_frame = single_frame;
            } else if st.current_frame.is_some()
                && !st.single_frame
                && now >= st.next_due
                && let Some(next_f) = st.ring.pop_front()
            {
                st.next_due = now + next_f.delay;
                st.current_frame = Some(next_f);
                st.current_seq = st.current_seq.wrapping_add(1);
            }
            let want_refill = !st.single_frame
                && (st.current_frame.is_none() || st.ring.len() < STREAMING_GIF_RING_FRAMES)
                && !st.refill_queued;
            if want_refill {
                st.refill_queued = true;
                enqueue_owner = Some(st.owner_worker);
            }
            let res_frame = st.current_frame.as_ref().map(|f| {
                let rem = st.next_due.saturating_duration_since(now).max(Duration::from_millis(16));
                (st.current_seq, f.clone(), rem)
            });
            let bytes = st.byte_len();
            let rec = res.touch_record(key);
            rec.gif_bytes = bytes;
            res_frame
        };

        if let Some(owner_worker) = enqueue_owner {
            self.owner.ensure_spawned();
            if let Ok(mut q) = self.owner.shared.queue.lock()
                && !q.shutdown
            {
                q.enqueue_gif_refill(key.clone(), epoch, owner_worker);
                self.owner.shared.condvar.notify_all();
            }
        }
        out
    }

    pub fn has_gifs(&self) -> bool {
        self.owner
            .shared
            .residency
            .lock()
            .ok()
            .is_some_and(|r| !r.gifs.is_empty() || !r.gif_streams.is_empty())
    }

    pub fn gif_keys(&self) -> Vec<MediaKey> {
        self.owner
            .shared
            .residency
            .lock()
            .ok()
            .map(|r| r.gifs.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn get_gif(&self, key: impl Into<MediaKey>) -> Option<GifAnimation> {
        let key = key.into();
        let epoch = self.current_epoch_for(&key)?;
        if !self.is_epoch_valid(&key, epoch) {
            return None;
        }
        self.owner
            .shared
            .residency
            .lock()
            .ok()
            .and_then(|r| r.gifs.get(&key).cloned())
    }

    pub fn insert_gif(
        &self,
        key: impl Into<MediaKey>,
        animation: GifAnimation,
        is_private: bool,
    ) {
        let key = key.into();
        let s = &self.owner.shared;
        let bytes = animation.byte_len();
        let evicted_origs = if let Ok(mut res) = s.residency.lock() {
            if is_private || key.is_ephemeral() {
                res.private_gif_keys.insert(key.clone());
            }
            res.gifs.insert(key.clone(), animation);
            let rec = res.touch_record(&key);
            rec.gif_bytes = bytes;
            res.enforce_budgets()
        } else {
            Vec::new()
        };
        s.apply_evicted_ephemeral_originals(evicted_origs);
    }

    pub fn ensure_gif(&self, key: impl Into<MediaKey>) -> Option<GifAnimation> {
        let key = key.into();
        let epoch = self.current_epoch_for(&key)?;
        if let Some(existing) = self.get_gif(&key) {
            return Some(existing);
        }

        let loaded = match &key {
            MediaKey::Ephemeral(_) => self
                .get_private_bytes(&key)
                .and_then(|bytes| GifAnimation::from_bytes(&bytes).ok())
                .map(|anim| (anim, true)),
            MediaKey::Disk(path) => GifAnimation::load_from_file(path)
                .ok()
                .map(|anim| (anim, false)),
        }?;

        if !self.is_epoch_valid(&key, epoch) {
            return None;
        }
        let (anim, is_priv) = loaded;
        self.insert_gif(key, anim.clone(), is_priv);
        Some(anim)
    }

    /// Purges all ephemeral `PrivateTab` media bytes, decoded RGBA buffers, dimensions,
    /// full-resolution tiles, and private GIF streams while preserving non-private public media.
    pub fn clear_private(&mut self) -> HashSet<MediaKey> {
        let s = &self.owner.shared;
        let scoped_priv_keys = s
            .ephemeral_scopes
            .write()
            .ok()
            .map(|mut sc| sc.take_private_keys())
            .unwrap_or_default();
        let mut purged_keys: HashSet<MediaKey> = scoped_priv_keys
            .into_iter()
            .map(MediaKey::Ephemeral)
            .collect();

        if let Ok(mut ep) = s.epochs.write() {
            ep.bump_global();
            if let Ok(mut guard) = s.private_bytes.write() {
                // Remove all keys flagged private in `ephemeral_scopes`, plus any legacy unscoped entries.
                let unflagged: Vec<String> = guard
                    .keys()
                    .filter(|k| {
                        s.ephemeral_scopes
                            .read()
                            .ok()
                            .is_none_or(|sc| !sc.meta.contains_key(*k))
                    })
                    .cloned()
                    .collect();
                for k in unflagged {
                    guard.remove(&k);
                    purged_keys.insert(MediaKey::Ephemeral(k));
                }
                for mk in &purged_keys {
                    if let Some(ek) = mk.as_ephemeral_key() {
                        guard.remove(ek);
                    }
                }
            }
            ep.key_epochs.retain(|key, _| !purged_keys.contains(key));
            if let Ok(mut dim_guard) = s.full_dimensions.write() {
                dim_guard.retain(|key, _| !purged_keys.contains(key));
            }
            if let Ok(mut res) = s.residency.lock() {
                let extra_priv = std::mem::take(&mut res.private_gif_keys);
                purged_keys.extend(extra_priv);
                res.preview_lru.retain_keys(|k| !purged_keys.contains(k));
                let mut unused = Vec::new();
                let to_evict: Vec<MediaKey> = purged_keys.iter().cloned().collect();
                for k in to_evict {
                    res.remove_full_res_key_internal(&k, &mut unused, true);
                }
            }
            if let Ok(mut g_guard) = s.pending_gpu_decodes.lock() {
                g_guard.retain(|(key, _, _)| !purged_keys.contains(key));
            }
            if let Ok(mut q) = s.queue.lock() {
                q.purge_private(&purged_keys);
                if q.is_idle() && !s.has_inflight_decodes() {
                    s.idle_condvar.notify_all();
                }
            }
        }
        crate::player::purge_ephemeral_player_files();
        purged_keys
    }

    pub fn clear_all(&mut self) {
        crate::player::purge_ephemeral_player_files();
        let s = &self.owner.shared;
        if let Ok(mut ep) = s.epochs.write() {
            ep.bump_global();
            ep.key_epochs.clear();
            if let Ok(mut guard) = s.private_bytes.write() {
                guard.clear();
            }
            if let Ok(mut scopes) = s.ephemeral_scopes.write() {
                scopes.clear_all();
            }
            if let Ok(mut dim_guard) = s.full_dimensions.write() {
                dim_guard.clear();
            }
            if let Ok(mut res) = s.residency.lock() {
                res.preview_lru.clear();
                res.tiled_renders.clear();
                res.transient_sources.clear();
                res.gifs.clear();
                res.private_gif_keys.clear();
                res.gif_streams.clear();
                res.records.clear();
                res.order.clear();
                res.pinned_keys.clear();
                res.pinned_tiled_keys.clear();
                res.surface_tiled_keys.clear();
                res.viewport_visible_this_frame.clear();
                res.viewport_tiled_this_frame.clear();
                res.tab_expanded_keys.clear();
                res.evicted_keys.clear();
            }
            if let Ok(mut g_guard) = s.pending_gpu_decodes.lock() {
                g_guard.clear();
            }
            if let Ok(mut q) = s.queue.lock() {
                q.clear_all();
                if q.is_idle() && !s.has_inflight_decodes() {
                    s.idle_condvar.notify_all();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, ImageFormat, Rgba, RgbaImage};
    use scry_core::TestSandbox;

    fn encode_solid_png(w: u32, h: u32, color: [u8; 4]) -> Vec<u8> {
        let img = RgbaImage::from_pixel(w, h, Rgba(color));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .expect("encode test png");
        out
    }

    fn encode_multi_frame_gif(frame_count: usize, w: u32, h: u32) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut buf);
            encoder.set_repeat(Repeat::Infinite).expect("set repeat");
            for idx in 0..frame_count {
                let c = ((idx * 37) % 255) as u8;
                let frame = Frame::from_parts(
                    RgbaImage::from_pixel(w, h, Rgba([c, 255u8.wrapping_sub(c), 90, 255])),
                    0,
                    0,
                    Delay::from_numer_denom_ms(25, 1),
                );
                encoder.encode_frame(frame).expect("encode gif frame");
            }
        }
        buf
    }

    fn encode_patterned_png(w: u32, h: u32, seed: u8) -> Vec<u8> {
        let mut raw = vec![0u8; (w as usize) * (h as usize) * 4];
        let mut state: u32 = u32::from(seed).wrapping_mul(0x9E37_79B9).wrapping_add(1);
        for px in raw.as_chunks_mut::<4>().0 {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            px[0] = (state & 0xFF) as u8;
            px[1] = ((state >> 8) & 0xFF) as u8;
            px[2] = ((state >> 16) & 0xFF) as u8;
            px[3] = 255;
        }
        let img = RgbaImage::from_raw(w, h, raw).expect("build patterned rgba");
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .expect("encode patterned png");
        out
    }

    fn encode_tinted_patterned_png(w: u32, h: u32, dom_rgb: [u8; 3], seed: u8) -> Vec<u8> {
        let mut raw = vec![0u8; (w as usize) * (h as usize) * 4];
        let mut state: u32 = u32::from(seed).wrapping_mul(0x85EB_CA6B).wrapping_add(1);
        for px in raw.as_chunks_mut::<4>().0 {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let jitter = (state & 0x0F) as u8;
            px[0] = dom_rgb[0].saturating_add(jitter);
            px[1] = dom_rgb[1].saturating_add(jitter);
            px[2] = dom_rgb[2].saturating_add(jitter);
            px[3] = 255;
        }
        let img = RgbaImage::from_raw(w, h, raw).expect("build tinted rgba");
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .expect("encode tinted png");
        out
    }

    #[tokio::test]
    async fn test_multi_worker_pool_parallel_execution_wait_until_idle_and_drop_join() {
        let sandbox = TestSandbox::new("media_store_multi_worker_pool");
        let expected_workers = std::thread::available_parallelism()
            .map(|n| n.get().clamp(2, 4))
            .unwrap_or(2);
        assert!((2..=4).contains(&expected_workers));

        let shared_priv: SharedPrivateBytes = Arc::new(RwLock::new(HashMap::new()));
        assert_eq!(Arc::strong_count(&shared_priv), 1);

        let store = MediaStore::with_shared_private_bytes(Arc::clone(&shared_priv));
        store.set_progressive_async(true);
        assert!(store.worker_thread_names().is_empty());

        let blocked_ephem = MediaKey::ephemeral("blocked_worker_0.png");
        store.store_private_bytes(&blocked_ephem, encode_patterned_png(1024, 1024, 7));

        let mut disk_keys = Vec::new();
        for idx in 0..3u8 {
            let p = sandbox.join(format!("parallel_{idx}.png"));
            std::fs::write(&p, encode_solid_png(640, 480, [idx * 60 + 20, 120, 200, 255]))
                .expect("write disk png");
            disk_keys.push(MediaKey::from(p.as_path()));
        }

        store.enqueue_direct_gpu_decode(blocked_ephem.clone());
        let (locked_tx, locked_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let holder_priv = Arc::clone(&shared_priv);
        let holder_thread = std::thread::spawn(move || {
            let _guard = holder_priv.write().expect("acquire private_bytes write guard");
            locked_tx.send(()).expect("signal write guard held");
            let _ = release_rx.recv();
        });
        locked_rx.recv().expect("wait for write guard");

        let notify = store.completion_notify();
        for dk in &disk_keys {
            store.enqueue_direct_gpu_decode(dk.clone());
        }

        let expected_names: Vec<String> = (0..expected_workers)
            .map(|i| format!("scry-media-worker-{i}"))
            .collect();
        assert_eq!(store.worker_thread_names(), expected_names);

        let mut completed_disk = HashSet::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        while completed_disk.len() < disk_keys.len() {
            for (k, _, img) in store.drain_pending_gpu_decodes() {
                if disk_keys.contains(&k) {
                    assert_eq!((img.width(), img.height()), (640, 480));
                    completed_disk.insert(k);
                }
            }
            if completed_disk.len() == disk_keys.len() {
                break;
            }
            let now = tokio::time::Instant::now();
            assert!(
                now < deadline,
                "Sibling media workers failed to complete disk decodes while worker 0 was blocked"
            );
            let _ = tokio::time::timeout(deadline - now, notify.notified()).await;
        }
        assert_eq!(completed_disk.len(), disk_keys.len());

        let _ = release_tx.send(());
        holder_thread.join().expect("join write guard holder");
        assert!(store.wait_for_background_idle(Duration::from_secs(5)));
        let remaining = store.drain_pending_gpu_decodes();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].0, blocked_ephem);
        assert_eq!((remaining[0].2.width(), remaining[0].2.height()), (1024, 1024));

        for idx in 0..4u8 {
            let p = sandbox.join(format!("drop_inflight_{idx}.png"));
            std::fs::write(&p, encode_patterned_png(900, 900, idx + 40)).expect("write drop png");
            let k = MediaKey::from(p.as_path());
            let _ = store.peek_or_enqueue_tiled_rgba(&k, 700, 700);
        }
        drop(store);
        assert_eq!(
            Arc::strong_count(&shared_priv),
            1,
            "All scry-media-worker-0..N threads must be joined before MediaStore::drop returns"
        );
    }

    #[test]
    fn test_per_key_inflight_decode_coalescing_shares_single_arc_and_cleans_up_on_invalid_decode() {
        use std::sync::Barrier;

        let sandbox = TestSandbox::new("media_store_decode_coalescing");
        let store = MediaStore::new();
        store.set_progressive_async(true);

        let bad_path = sandbox.join("corrupt_then_valid.png");
        std::fs::write(&bad_path, b"not-a-valid-image-stream").expect("write corrupt file");
        let bad_key = MediaKey::from(bad_path.as_path());

        let bad_barrier = Arc::new(Barrier::new(3));
        let (bad_r1, bad_r2) = std::thread::scope(|s| {
            let st1 = store.shallow_static_clone();
            let b1 = Arc::clone(&bad_barrier);
            let k1 = bad_key.clone();
            let h1 = s.spawn(move || {
                b1.wait();
                st1.resolve_full_image_with_epoch(&k1)
            });

            let st2 = store.shallow_static_clone();
            let b2 = Arc::clone(&bad_barrier);
            let k2 = bad_key.clone();
            let h2 = s.spawn(move || {
                b2.wait();
                st2.resolve_full_image_with_epoch(&k2)
            });

            store.enqueue_direct_gpu_decode(bad_key.clone());
            let _ = store.peek_or_enqueue_tiled_rgba(&bad_key, 400, 300);
            bad_barrier.wait();

            (
                h1.join().expect("join bad_r1"),
                h2.join().expect("join bad_r2"),
            )
        });
        assert!(bad_r1.is_none());
        assert!(bad_r2.is_none());
        assert!(store.wait_for_background_idle(Duration::from_secs(5)));

        std::fs::write(&bad_path, encode_solid_png(320, 240, [30, 180, 90, 255]))
            .expect("overwrite valid png");
        store.invalidate_key(&bad_key);
        let (_, recovered) = store
            .resolve_full_image_with_epoch(&bad_key)
            .expect("decode recovered png");
        assert_eq!((recovered.width(), recovered.height()), (320, 240));

        let heavy_path = sandbox.join("coalesced_heavy.png");
        std::fs::write(&heavy_path, encode_patterned_png(1600, 1200, 99))
            .expect("write heavy patterned png");
        let heavy_key = MediaKey::from(heavy_path.as_path());

        let barrier = Arc::new(Barrier::new(3));
        let (res_a, res_b) = std::thread::scope(|s| {
            let st_a = store.shallow_static_clone();
            let b_a = Arc::clone(&barrier);
            let k_a = heavy_key.clone();
            let h_a = s.spawn(move || {
                b_a.wait();
                st_a.resolve_full_image_with_epoch(&k_a)
            });

            let st_b = store.shallow_static_clone();
            let b_b = Arc::clone(&barrier);
            let k_b = heavy_key.clone();
            let h_b = s.spawn(move || {
                b_b.wait();
                st_b.resolve_full_image_with_epoch(&k_b)
            });

            store.enqueue_direct_gpu_decode(heavy_key.clone());
            let _ = store.peek_or_enqueue_tiled_rgba(&heavy_key, 1200, 900);
            barrier.wait();

            (
                h_a.join().expect("join caller A"),
                h_b.join().expect("join caller B"),
            )
        });

        assert!(store.wait_for_background_idle(Duration::from_secs(5)));
        let (_, arc_a) = res_a.expect("caller A full image");
        let (_, arc_b) = res_b.expect("caller B full image");
        let gpu_decodes = store.drain_pending_gpu_decodes();
        let (_, _, arc_gpu) = gpu_decodes
            .iter()
            .find(|(k, _, _)| k == &heavy_key)
            .expect("DirectGpu decode for heavy_key");
        let (_, arc_cached) = store
            .resolve_full_image_with_epoch(&heavy_key)
            .expect("cached full image for heavy_key");

        assert!(Arc::ptr_eq(&arc_a, &arc_b));
        assert!(Arc::ptr_eq(&arc_a, arc_gpu));
        assert!(Arc::ptr_eq(&arc_a, &arc_cached));
        assert!(store.has_cached_tiled_render(&heavy_key, 1200, 900));

        let mut pair_keys = Vec::new();
        for idx in 0..4u8 {
            let p = sandbox.join(format!("worker_pair_{idx}.png"));
            std::fs::write(&p, encode_patterned_png(1400, 1050, idx + 10))
                .expect("write worker pair png");
            pair_keys.push(MediaKey::from(p.as_path()));
        }
        for k in &pair_keys {
            let _ = store.peek_or_enqueue_tiled_rgba(k, 700, 525);
            store.enqueue_direct_gpu_decode(k.clone());
        }
        assert!(store.wait_for_background_idle(Duration::from_secs(10)));
        let pair_gpu = store.drain_pending_gpu_decodes();
        for k in &pair_keys {
            let (_, _, gpu_img) = pair_gpu
                .iter()
                .find(|(gk, _, _)| gk == k)
                .expect("pair DirectGpu decode");
            let (_, cached_img) = store
                .resolve_full_image_with_epoch(k)
                .expect("pair cached full image");
            assert!(Arc::ptr_eq(gpu_img, &cached_img));
            assert!(store.has_cached_tiled_render(k, 700, 525));
        }
    }

    #[test]
    fn test_multi_worker_epoch_safety_on_clear_private_and_evict_key_while_decodes_in_flight() {
        use std::sync::Barrier;

        let sandbox = TestSandbox::new("media_store_multi_worker_epoch_safety");
        let mut store = MediaStore::new();
        store.set_progressive_async(true);

        let mut priv_keys = Vec::new();
        for idx in 0..6u8 {
            let k = MediaKey::ephemeral(format!("secret_inflight_{idx}.png"));
            store.store_private_bytes(
                &k,
                encode_tinted_patterned_png(1600, 1200, [200, 20, 140], idx + 1),
            );
            priv_keys.push(k);
        }

        let start_barrier = Arc::new(Barrier::new(2));
        let preview_key = priv_keys[0].clone();
        let in_flight_preview = std::thread::scope(|s| {
            let st_reader = store.shallow_static_clone();
            let b_reader = Arc::clone(&start_barrier);
            let pk = preview_key.clone();
            let reader_handle = s.spawn(move || {
                b_reader.wait();
                st_reader.resolve_preview_buffer(&pk)
            });

            for k in &priv_keys {
                store.enqueue_direct_gpu_decode(k.clone());
                let _ = store.peek_or_enqueue_tiled_rgba(k, 1000, 750);
            }
            start_barrier.wait();
            std::thread::sleep(Duration::from_millis(3));
            let purged = store.clear_private();
            assert_eq!(purged.len(), priv_keys.len());

            reader_handle.join().expect("join preview reader")
        });

        assert!(in_flight_preview.is_none());
        assert!(store.wait_for_background_idle(Duration::from_secs(10)));
        assert!(store.drain_pending_gpu_decodes().is_empty());
        for k in &priv_keys {
            assert!(!store.has_private_bytes(k));
            assert!(!store.has_cached_full_media(k));
            assert_eq!(store.cached_tiled_render_count_for(k), 0);
            assert!(store.peek_preview_buffer(k).is_none());
            assert_eq!(store.resolve_full_dimensions(k), None);
        }

        let target_path = sandbox.join("mutable_media.png");
        let tmp_green_path = sandbox.join("mutable_media.green.tmp");
        std::fs::write(
            &target_path,
            encode_tinted_patterned_png(1600, 1200, [220, 10, 10], 51),
        )
        .expect("write initial red png");
        std::fs::write(
            &tmp_green_path,
            encode_tinted_patterned_png(1600, 1200, [10, 220, 20], 77),
        )
        .expect("write replacement green png");

        let disk_key = MediaKey::from(target_path.as_path());
        let stale_epoch = store.current_epoch_for(&disk_key).expect("initial disk epoch");

        store.enqueue_direct_gpu_decode(disk_key.clone());
        let _ = store.peek_or_enqueue_tiled_rgba(&disk_key, 800, 600);
        std::thread::sleep(Duration::from_millis(2));

        std::fs::rename(&tmp_green_path, &target_path).expect("atomic rename to green png");
        store.invalidate_key(&disk_key);
        assert!(!store.is_epoch_valid(&disk_key, stale_epoch));

        store.enqueue_direct_gpu_decode(disk_key.clone());
        let _ = store.peek_or_enqueue_tiled_rgba(&disk_key, 800, 600);
        assert!(store.wait_for_background_idle(Duration::from_secs(10)));

        let gpu_items = store.drain_pending_gpu_decodes();
        assert_eq!(gpu_items.len(), 1);
        let (got_key, got_ep, got_gpu_img) = &gpu_items[0];
        assert_eq!(got_key, &disk_key);
        assert!(store.is_epoch_valid(&disk_key, *got_ep));
        let px_gpu = got_gpu_img.get_pixel(0, 0).0;
        assert!(px_gpu[1] >= 220 && px_gpu[0] < 40);

        let (_, full_img) = store
            .resolve_full_image_with_epoch(&disk_key)
            .expect("fresh full image");
        assert!(Arc::ptr_eq(got_gpu_img, &full_img));

        let tiled = store
            .peek_or_enqueue_tiled_rgba(&disk_key, 800, 600)
            .expect("fresh cached 800x600 tiles");
        let tile0_px = &tiled.tiles[0].rgba[0..4];
        assert!(tile0_px[1] >= 200 && tile0_px[0] < 50);
    }

    #[test]
    fn test_byte_budgeted_residency_warm_lru_evict_on_collapse_pin_scopes_and_single_tile_size() {
        let sandbox = TestSandbox::new("media_store_byte_residency");
        let store = MediaStore::new();

        let mut keys = Vec::new();
        for idx in 0..4u8 {
            let p = sandbox.join(format!("expand_{idx}.png"));
            std::fs::write(&p, encode_patterned_png(1000, 1000, idx + 1)).expect("write png");
            keys.push(MediaKey::from(p.as_path()));
        }

        // 1. Single-size tile invariant: resizing / zooming `keys[0]` across 3 dimensions keeps strictly 1 cached tile set!
        let _ = store.resolve_tiled_rgba(&keys[0], 600, 600).expect("600x600");
        let _ = store.resolve_tiled_rgba(&keys[0], 800, 800).expect("800x800");
        let _ = store
            .resolve_tiled_rgba(&keys[0], 1000, 1000)
            .expect("1000x1000");
        assert_eq!(
            store.cached_tiled_render_count_for(&keys[0]),
            1,
            "Superseded (width, height) tile renders for the same MediaKey must be pruned immediately"
        );
        assert!(!store.has_cached_tiled_render(&keys[0], 600, 600));
        assert!(store.has_cached_tiled_render(&keys[0], 1000, 1000));

        // 2. WarmLru byte budget (set to 9 MiB -> holds at most two 4 MiB 1000x1000 RGBA renders when unpinned):
        store.set_residency_config(MediaResidencyConfig {
            policy: MediaResidencyPolicy::WarmLru,
            pin_scope: MediaPinScope::ViewportVisible,
            warm_budget_bytes: 9 * 1024 * 1024,
            thumbnail_budget_bytes: 8 * 1024 * 1024,
        });
        let _ = store.drain_evicted_keys();

        for k in &keys[0..3] {
            let _ = store.resolve_tiled_rgba(k, 1000, 1000).expect("tile render");
        }
        let stats = store.residency_stats();
        assert!(
            stats.warm_unpinned_bytes <= 9 * 1024 * 1024,
            "Warm unpinned bytes ({}) must never exceed 9 MiB budget",
            stats.warm_unpinned_bytes
        );
        assert!(!store.has_cached_tiled_render(&keys[0], 1000, 1000));
        assert!(store.has_cached_tiled_render(&keys[1], 1000, 1000));
        assert!(store.has_cached_tiled_render(&keys[2], 1000, 1000));
        let evicted = store.drain_evicted_keys();
        assert!(evicted.contains(&keys[0]));

        // 3. EvictOnCollapse + ActiveTabExpanded vs ViewportVisible:
        store.set_residency_config(MediaResidencyConfig {
            policy: MediaResidencyPolicy::EvictOnCollapse,
            pin_scope: MediaPinScope::ActiveTabExpanded,
            warm_budget_bytes: 9 * 1024 * 1024,
            thumbnail_budget_bytes: 8 * 1024 * 1024,
        });
        // Switching to EvictOnCollapse immediately drops unpinned warm entries!
        assert_eq!(store.residency_stats().warm_unpinned_bytes, 0);
        let _ = store.drain_evicted_keys();

        // Pin `keys[3]` on active tab 42, resolve thumbnail + full tile, then scroll off-screen (`finish_residency_frame` with empty viewport):
        store.set_active_tabs(HashSet::from([42]));
        store.pin_tab_expanded(42, &keys[3]);
        let _ = store.resolve_preview_buffer(&keys[3]).expect("thumb");
        let _ = store
            .resolve_tiled_rgba(&keys[3], 1000, 1000)
            .expect("pinned tile");
        store.finish_residency_frame();
        assert!(
            store.has_cached_tiled_render(&keys[3], 1000, 1000),
            "ActiveTabExpanded must keep off-screen expanded media on active tab 42 pinned"
        );

        // Collapse `keys[3]`: full-res tiles evict immediately while thumbnail stays in isolated 8 MiB floor!
        store.notify_media_collapsed(Some(42), &keys[3]);
        assert!(!store.has_cached_tiled_render(&keys[3], 1000, 1000));
        assert!(
            store.peek_preview_buffer(&keys[3]).is_some(),
            "Collapsing full-res media under EvictOnCollapse must preserve isolated thumbnail preview"
        );
        assert!(store.drain_evicted_keys().contains(&keys[3]));

        // 4. Ephemeral screenshot scope (`without_progressive_async`) leaves 0 new full-res entries in live store:
        let snap_store = store.without_progressive_async();
        let shot_tiles = snap_store
            .resolve_tiled_rgba(&keys[0], 900, 900)
            .expect("screenshot sync tiles");
        assert_eq!(shot_tiles.physical_width, 900);
        assert!(
            !store.has_cached_tiled_render(&keys[0], 900, 900),
            "Ephemeral screenshot scope must not pollute live MediaStore full-res caches"
        );
    }

    #[test]
    fn test_scoped_ephemeral_unpinned_original_demotion_and_streaming_4_frame_gif_ring() {
        let store = MediaStore::new();
        store.set_progressive_async(true);
        store.set_residency_config(MediaResidencyConfig {
            policy: MediaResidencyPolicy::EvictOnCollapse,
            pin_scope: MediaPinScope::ViewportVisible,
            warm_budget_bytes: 32 * 1024 * 1024,
            thumbnail_budget_bytes: 16 * 1024 * 1024,
        });

        // 1. Unpinned public XStream tab 7: Thumbnail stays resident while FullOriginal evicts on collapse!
        let thumb_k = MediaKey::ephemeral("x_7_thumb_m1.png");
        let orig_k = MediaKey::ephemeral("x_7_orig_m1.png");
        let priv_k = MediaKey::ephemeral("priv_99_secret.png");
        store.store_ephemeral_bytes(
            7,
            EphemeralMediaRole::Thumbnail,
            false,
            &thumb_k,
            encode_solid_png(64, 64, [20, 90, 200, 255]),
        );
        store.store_ephemeral_bytes(
            7,
            EphemeralMediaRole::FullOriginal,
            false,
            &orig_k,
            encode_patterned_png(800, 600, 12),
        );
        store.store_ephemeral_bytes(
            99,
            EphemeralMediaRole::FullOriginal,
            true,
            &priv_k,
            encode_solid_png(128, 128, [220, 40, 90, 255]),
        );
        assert!(store.has_private_bytes(&thumb_k));
        assert!(store.has_private_bytes(&orig_k));
        assert!(store.has_private_bytes(&priv_k));

        // Collapse `orig_k`: unpinned public FullOriginal bytes free immediately; thumbnail & PrivateTab secret survive!
        store.notify_media_collapsed(Some(7), &orig_k);
        assert!(
            !store.has_private_bytes(&orig_k),
            "Collapsed unpinned FullOriginal must be reclaimed under residency policy"
        );
        assert!(store.has_private_bytes(&thumb_k));
        assert!(store.has_private_bytes(&priv_k));

        // Closing tab 7 purges `thumb_k` in O(1) without touching PrivateTab 99:
        let closed_7 = store.purge_tab_ephemeral(7);
        assert!(closed_7.contains(&thumb_k));
        assert!(!store.has_private_bytes(&thumb_k));
        assert!(store.has_private_bytes(&priv_k));

        // 2. 20-frame animated GIF streamed through 4-frame ring (`<= STREAMING_GIF_RING_FRAMES + 1` buffered frames):
        let gif_k = MediaKey::ephemeral("priv_99_anim.gif");
        store.store_ephemeral_bytes(
            99,
            EphemeralMediaRole::FullOriginal,
            true,
            &gif_k,
            encode_multi_frame_gif(20, 64, 64),
        );
        let _ = store.poll_gif_stream_frame(Some(99), &gif_k);
        assert!(store.wait_for_background_idle(Duration::from_secs(5)));
        let (seq1, f1, _) = store
            .poll_gif_stream_frame(Some(99), &gif_k)
            .expect("streamed frame 1");
        assert_eq!((f1.width, f1.height), (64, 64));
        let stats = store.residency_stats();
        assert_eq!(stats.streaming_gif_count, 1);
        assert!(
            stats.streaming_gif_frames_buffered <= STREAMING_GIF_RING_FRAMES + 1,
            "20-frame GIF must buffer at most {} frames in ring, got {}",
            STREAMING_GIF_RING_FRAMES + 1,
            stats.streaming_gif_frames_buffered
        );

        std::thread::sleep(Duration::from_millis(35));
        let (seq2, _, _) = store
            .poll_gif_stream_frame(Some(99), &gif_k)
            .expect("streamed frame 2");
        assert!(seq2 > seq1, "Streaming GIF ring must advance frame sequence");

        // Collapsing GIF drops streaming state to 0 buffered frames immediately!
        store.notify_media_collapsed(Some(99), &gif_k);
        let post_collapse = store.residency_stats();
        assert_eq!(post_collapse.streaming_gif_count, 0);
        assert_eq!(post_collapse.streaming_gif_frames_buffered, 0);
    }

    #[test]
    fn test_sync_tab_expanded_keys_stash_thumbnails_history_prune_and_active_purge_preservation() {
        let store = MediaStore::new();
        store.set_residency_config(MediaResidencyConfig {
            policy: MediaResidencyPolicy::EvictOnCollapse,
            pin_scope: MediaPinScope::ActiveTabExpanded,
            warm_budget_bytes: 16 * 1024 * 1024,
            thumbnail_budget_bytes: 16 * 1024 * 1024,
        });
        store.set_active_tabs(HashSet::from([11]));

        let thumb_k = MediaKey::ephemeral("x_11_thumb_a.png");
        let orig_a = MediaKey::ephemeral("x_11_orig_a.png");
        let orig_b = MediaKey::ephemeral("x_11_orig_b.png");
        store.store_ephemeral_bytes(
            11,
            EphemeralMediaRole::Thumbnail,
            false,
            &thumb_k,
            encode_solid_png(64, 64, [10, 80, 190, 255]),
        );
        store.store_ephemeral_bytes(
            11,
            EphemeralMediaRole::FullOriginal,
            false,
            &orig_a,
            encode_patterned_png(512, 512, 31),
        );
        store.store_ephemeral_bytes(
            11,
            EphemeralMediaRole::FullOriginal,
            false,
            &orig_b,
            encode_patterned_png(512, 512, 32),
        );

        // 1. Bulk sync (`sync_tab_expanded_keys`) pins `{orig_a, orig_b}` on active tab 11; shrinking to `{orig_a}` evicts `orig_b` immediately:
        store.sync_tab_expanded_keys(11, HashSet::from([orig_a.clone(), orig_b.clone()]));
        store.record_gpu_texture_bytes(&orig_a, 512, 512);
        store.record_gpu_texture_bytes(&orig_b, 512, 512);
        store.finish_residency_frame();
        assert!(store.has_private_bytes(&orig_a));
        assert!(store.has_private_bytes(&orig_b));

        store.sync_tab_expanded_keys(11, HashSet::from([orig_a.clone()]));
        assert!(store.has_private_bytes(&orig_a));
        assert!(
            !store.has_private_bytes(&orig_b),
            "Bulk collapse via sync_tab_expanded_keys must demote and evict unselected FullOriginals"
        );

        // 2. Manual `purge_cached_media` drops decoded pixels & previews while preserving active-tab expanded `orig_a` source bytes:
        let _ = store.resolve_preview_buffer(&thumb_k).expect("thumb preview");
        let purged_set = store.purge_cached_media();
        assert!(purged_set.contains(&thumb_k));
        assert!(store.peek_preview_buffer(&thumb_k).is_none());
        assert!(
            store.has_private_bytes(&orig_a),
            "Active-tab expanded FullOriginal source bytes must survive manual cache purge so open expanded cards do not stall"
        );
        assert!(store.has_private_bytes(&thumb_k));

        // 3. Stashing tab 11 (`purge_tab_ephemeral_originals`) frees `orig_a` while keeping `thumb_k` for Undo Close Tab,
        //    and `prune_closed_ephemeral_tabs` reclaims `thumb_k` once tab 11 ages out of undo history:
        let stash_evicted = store.purge_tab_ephemeral_originals(11);
        assert!(stash_evicted.contains(&orig_a));
        assert!(!store.has_private_bytes(&orig_a));
        assert!(
            store.has_private_bytes(&thumb_k),
            "Stashing a non-private tab must keep compact thumbnails intact for Undo Close Tab"
        );

        assert!(store.prune_closed_ephemeral_tabs(&HashSet::from([11])).is_empty());
        assert!(store.has_private_bytes(&thumb_k));

        let pruned_history = store.prune_closed_ephemeral_tabs(&HashSet::new());
        assert!(pruned_history.contains(&thumb_k));
        assert!(!store.has_private_bytes(&thumb_k));
    }

    #[test]
    fn test_media_store_no_repeat_eviction_churn_and_overwrite_emits_adapter_invalidation() {
        let store = MediaStore::new();
        store.set_residency_config(MediaResidencyConfig {
            policy: MediaResidencyPolicy::EvictOnCollapse,
            pin_scope: MediaPinScope::ViewportVisible,
            warm_budget_bytes: 0,
            thumbnail_budget_bytes: 4 * 1024 * 1024,
        });

        let orig_k = MediaKey::ephemeral("churn_tab1_orig");
        let bytes_v1 = encode_solid_png(16, 16, [255, 0, 0, 255]);
        let bytes_v2 = encode_solid_png(16, 16, [0, 255, 0, 255]);

        store.set_active_tabs(HashSet::from([1]));
        store.store_ephemeral_bytes(1, EphemeralMediaRole::FullOriginal, false, &orig_k, bytes_v1);
        store.mark_expanded_visible(Some(1), &orig_k, Some((16, 16)));
        store.finish_surface_pass(1);
        let _ = store.drain_evicted_keys();
        assert!(store.is_key_resident(&orig_k));

        // Switch away to Tab 2: first surface pass evicts decoded GPU/tiled payload ONCE,
        // while keeping compressed bytes resident for live Tab 1.
        store.set_active_tabs(HashSet::from([2]));
        store.finish_surface_pass(1);
        let first_evicted = store.drain_evicted_keys();
        assert!(
            first_evicted.contains(&orig_k),
            "first pass after tab switch must evict GPU/decoded payload once"
        );
        assert!(
            store.is_key_resident(&orig_k),
            "compressed ephemeral bytes stay resident while Tab 1 is still live"
        );

        // Subsequent frames on Tab 2 must NOT re-emit orig_k into evicted_keys!
        store.finish_surface_pass(1);
        let second_evicted = store.drain_evicted_keys();
        assert!(
            !second_evicted.contains(&orig_k),
            "subsequent frames while inactive must not thrash evicted_keys every frame"
        );

        // Overwriting an existing ephemeral key must emit adapter invalidation so egui calls forget_image!
        store.store_ephemeral_bytes(1, EphemeralMediaRole::FullOriginal, false, &orig_k, bytes_v2);
        let overwrite_evicted = store.drain_evicted_keys();
        assert!(
            overwrite_evicted.contains(&orig_k),
            "overwriting an existing ephemeral key must emit adapter eviction so egui drops stale texture"
        );
    }

    #[test]
    fn test_blur_rgba_box_blends_surface_and_rejects_truncated_buffers() {
        let truncated = DecodedRgbaBuffer {
            width: 4,
            height: 4,
            rgba: std::sync::Arc::from(vec![0u8; 8]),
        };
        assert!(blur_rgba_box(&truncated, [100, 120, 140]).is_empty());
        assert!(blur_rgba_box_grid(&truncated, 0, 4, [100, 120, 140]).is_empty());

        let solid = DecodedRgbaBuffer {
            width: 4,
            height: 4,
            rgba: std::sync::Arc::from([200u8, 100, 40, 255].repeat(16)),
        };
        let blurred = blur_rgba_box(&solid, [60, 80, 100]);
        assert_eq!(
            blurred.len(),
            (SENSITIVE_BLUR_DIM * SENSITIVE_BLUR_DIM * 4) as usize
        );
        // 50/50 blend: (200/2 + 60/2, 100/2 + 80/2, 40/2 + 100/2, 255) = (130, 90, 70, 255)
        assert_eq!(&blurred[0..4], &[130, 90, 70, 255]);
    }

    #[test]
    fn test_try_load_capped_rgba_sniffs_format_on_mismatched_extension() {
        let sb = scry_core::TestSandbox::new("media_sniff_mismatched_ext");
        // Write valid PNG bytes under a `.jpeg` extension (same failure mode as Reddit `?auto=webp`
        // WebP bytes persisted under `.jpeg` where bare `image::open` fails on extension mismatch).
        let img = image::RgbaImage::from_pixel(6, 4, image::Rgba([40, 120, 200, 255]));
        let mut png_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .expect("encode png");
        let fake_jpeg_path = sb.path().join("reddit_auto_webp.jpeg");
        std::fs::write(&fake_jpeg_path, &png_bytes).expect("write mismatched ext");

        let decoded = try_load_capped_rgba_from_path(&fake_jpeg_path)
            .expect("decoder must sniff magic bytes instead of failing on .jpeg extension");
        assert_eq!((decoded.width, decoded.height), (6, 4));
    }

    #[test]
    fn test_transcode_mp4_to_gif_validation_and_roundtrip() {
        assert!(transcode_mp4_to_gif_bytes(&[], false).is_err());
        if !is_ffmpeg_available() {
            return;
        }
        // Generate a tiny 2-frame faststart MP4 in memory via ffmpeg and verify transcoding to GIF.
        let out = std::process::Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=blue:s=16x16:d=0.2:r=10",
                "-pix_fmt",
                "yuv420p",
                "-movflags",
                "frag_keyframe+empty_moov",
                "-f",
                "mp4",
                "pipe:1",
            ])
            .output()
            .expect("generate synthetic mp4");
        assert!(out.status.success(), "ffmpeg synthetic mp4 generation failed");
        let gif_bytes = transcode_mp4_to_gif_bytes(&out.stdout, false)
            .expect("zero-disk pipe MP4-to-GIF transcode must succeed");
        assert!(gif_bytes.starts_with(b"GIF8"));
        let anim = GifAnimation::from_bytes(&gif_bytes).expect("transcoded GIF must decode");
        assert!(anim.frame_count() >= 1);
    }

    #[test]
    fn tiled_cpu_lanczos3_downscales_smoothly_and_clamps_upscale() {
        let store = MediaStore::new();
        // 64x64 1px alternating black/white checkerboard (worst-case aliasing pattern).
        let mut img = image::RgbaImage::new(64, 64);
        for y in 0..64 {
            for x in 0..64 {
                let v = if (x + y) % 2 == 0 { 0u8 } else { 255u8 };
                img.put_pixel(x, y, image::Rgba([v, v, v, 255]));
            }
        }
        let mut png_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .expect("encode checkerboard png");
        let key = MediaKey::ephemeral("tiled_lanczos3_checkerboard");
        store.store_private_bytes(&key, png_bytes);

        // 1. 4x downscale (64x64 -> 16x16): Lanczos3 averages the checkerboard into mid-gray,
        //    never aliased pure black/white.
        let down = store
            .resolve_tiled_rgba(key.clone(), 16, 16)
            .expect("tiled downscale");
        assert_eq!(down.physical_width, 16);
        assert_eq!(down.physical_height, 16);
        assert_eq!(down.tiles.len(), 1);
        let tile = &down.tiles[0];
        let mid_idx = ((8 * 16 + 8) * 4) as usize;
        let mid_r = tile.rgba[mid_idx];
        assert!(
            (96..=160).contains(&mid_r),
            "Lanczos3 4x downscale of 1px checkerboard should average near 128, got {mid_r}"
        );

        // 2. Upscale request (64x64 -> 256x256): clamped to source 64x64 so CPU never allocates > source.
        let up = store
            .resolve_tiled_rgba(key, 256, 256)
            .expect("tiled clamped upscale");
        assert_eq!(up.physical_width, 64);
        assert_eq!(up.physical_height, 64);
    }

    #[test]
    fn test_same_key_rendered_at_two_sizes_in_same_frame_does_not_oscillate_thumbnail_and_full() {
        let store = MediaStore::new();
        let key = MediaKey::ephemeral("private_thread_img_1.png");
        store.store_private_bytes(&key, encode_patterned_png(1200, 900, 7));

        // 1. Egui lifecycle (tiled lookups inside begin_surface_pass..finish_surface_pass) with
        //    rapid 10ms frames (< 35ms resize debounce) must NOT livelock or oscillate.
        let mut both_hit = false;
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            store.begin_surface_pass(1);
            store.mark_expanded_visible(Some(1), &key, Some((1200, 900)));
            let main_hit = store.peek_or_enqueue_tiled_rgba_with_epoch(&key, 700, 525);
            let nested_hit = store.peek_or_enqueue_tiled_rgba_with_epoch(&key, 420, 315);
            store.finish_surface_pass(1);
            if main_hit.is_some() && nested_hit.is_some() {
                both_hit = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            both_hit,
            "Both active tiled sizes (700x525 & 420x315) must converge under 10ms repaint loop without livelock"
        );
        // Subsequent frames must remain 100% hit for both sizes with zero oscillation.
        for frame in 0..4 {
            store.begin_surface_pass(1);
            store.mark_expanded_visible(Some(1), &key, Some((1200, 900)));
            let main_hit = store.peek_or_enqueue_tiled_rgba_with_epoch(&key, 700, 525);
            let nested_hit = store.peek_or_enqueue_tiled_rgba_with_epoch(&key, 420, 315);
            store.finish_surface_pass(1);
            assert!(
                main_hit.is_some() && nested_hit.is_some(),
                "Egui frame {frame}: same MediaKey oscillated (main={}, nested={})",
                main_hit.is_some(),
                nested_hit.is_some()
            );
        }

        // Once the nested quote / secondary size closes, the next surface pass prunes 420x315 cleanly.
        store.begin_surface_pass(1);
        store.mark_expanded_visible(Some(1), &key, Some((1200, 900)));
        assert!(store.peek_or_enqueue_tiled_rgba_with_epoch(&key, 700, 525).is_some());
        store.finish_surface_pass(1);
        assert_eq!(store.cached_tiled_render_count_for(&key), 1);
        assert!(store.has_cached_tiled_render(&key, 700, 525));
        assert!(!store.has_cached_tiled_render(&key, 420, 315));

        // 2. Iced lifecycle: view() calls begin/finish_surface_pass, then draw() calls
        //    peek_or_enqueue_tiled_rgba_with_epoch while active_surface_id == None.
        let mut iced_both_hit = false;
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            store.begin_surface_pass(2);
            store.mark_expanded_visible(Some(1), &key, Some((1200, 900)));
            store.finish_surface_pass(2);
            // Draw phase runs after finish_surface_pass:
            let main_hit = store.peek_or_enqueue_tiled_rgba_with_epoch(&key, 700, 525);
            let nested_hit = store.peek_or_enqueue_tiled_rgba_with_epoch(&key, 380, 285);
            if main_hit.is_some() && nested_hit.is_some() {
                iced_both_hit = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            iced_both_hit,
            "Iced post-finish_surface_pass draw phase must keep both active tiled sizes resident"
        );
        // Verify collapse & purge clean up tiled pins cleanly.
        store.notify_media_collapsed(Some(1), &key);
        assert!(!store.is_tiled_size_active(&key, 700, 525));
        assert!(!store.is_tiled_size_active(&key, 380, 285));
        let _ = store.purge_cached_media();
        assert_eq!(store.cached_tiled_render_count_for(&key), 0);
    }

    #[test]
    fn decode_image_with_limits_rejects_pixel_bomb_png_header_without_oom() {
        // Minimal PNG signature + IHDR chunk claiming 20_000 x 20_000 RGBA (1.6 GiB raw).
        let mut png = Vec::new();
        png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        let mut ihdr_body = Vec::new();
        ihdr_body.extend_from_slice(b"IHDR");
        ihdr_body.extend_from_slice(&20_000u32.to_be_bytes()); // width
        ihdr_body.extend_from_slice(&20_000u32.to_be_bytes()); // height
        ihdr_body.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
        // CRC32 over "IHDR" + 13 data bytes
        let mut crc: u32 = 0xFFFF_FFFF;
        for &b in &ihdr_body {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if (crc & 1) != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        crc ^= 0xFFFF_FFFF;
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(&ihdr_body);
        png.extend_from_slice(&crc.to_be_bytes());
        // Empty IEND
        png.extend_from_slice(&0u32.to_be_bytes());
        png.extend_from_slice(b"IEND\xAE\x42\x60\x82");

        let res = decode_image_with_limits(&png, MAX_DECODE_IMAGE_DIM, MAX_DECODE_ALLOC_BYTES);
        assert!(
            res.is_err(),
            "20_000x20_000 PNG pixel bomb must be rejected by decode_image_with_limits"
        );
        assert!(
            load_capped_rgba_from_bytes(&png).is_none(),
            "load_capped_rgba_from_bytes must reject 20_000x20_000 PNG"
        );

        // Oversized GIF logical screen descriptor (10_000 x 10_000) must be rejected before frame decode.
        let mut gif = Vec::new();
        gif.extend_from_slice(b"GIF89a");
        gif.extend_from_slice(&10_000u16.to_le_bytes());
        gif.extend_from_slice(&10_000u16.to_le_bytes());
        gif.extend_from_slice(&[0x00, 0x00, 0x00, b';']);
        assert!(
            GifAnimation::from_bytes(&gif).is_err(),
            "10_000x10_000 GIF canvas must be rejected by GifAnimation::from_bytes"
        );

        // Tall vertical infographic/webcomic (1x20_000, well within 128 MiB alloc) must decode cleanly.
        let tall_img = image::RgbaImage::new(1, 20_000);
        let mut tall_png = Vec::new();
        tall_img
            .write_to(&mut Cursor::new(&mut tall_png), image::ImageFormat::Png)
            .expect("encode 1x20_000 PNG");
        let decoded_tall =
            decode_image_with_limits(&tall_png, MAX_DECODE_IMAGE_DIM, MAX_DECODE_ALLOC_BYTES)
                .expect("1x20_000 tall infographic must decode within 32_768 height & 128 MiB alloc");
        assert_eq!(decoded_tall.width(), 1);
        assert_eq!(decoded_tall.height(), 20_000);
    }
}
