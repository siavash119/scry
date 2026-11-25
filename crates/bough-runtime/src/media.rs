//! Toolkit-independent `MediaStore`, `"bough-media-worker"` background RGBA/tile decoder,
//! `GifAnimation` RGBA frame sequences, fast header dimension probing, and `MediaCacheEpoch`
//! private-browsing invalidation.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::{BufReader, Cursor};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};

use bough_core::MediaKey;
use image::AnimationDecoder;
use image::codecs::gif::GifDecoder;

/// Maximum RGBA pixel count (`width * height` = `512_000` RGBA pixels, `< 2 MiB`) so synchronous
/// preview and tile texture uploads stay bounded without blocking window resize passes.
pub const MAX_SYNC_RGBA_PIXELS: u32 = 512_000;

/// Maximum pixel width (`2048`px) per [`RgbaTile`] so every tile fits inside a standard `2048x2048`
/// GPU texture-atlas layer without driver slicing.
pub const MAX_ATLAS_TILE_WIDTH: u32 = 2048;

const MAX_CACHED_IMAGE_HANDLES: usize = 2048;
const MAX_CACHED_FULL_IMAGES: usize = 128;
const MAX_CACHED_TILED_RENDERS: usize = 256;
const RESIZE_SETTLE_DEBOUNCE: Duration = Duration::from_millis(35);

type PrivateBytesMap = HashMap<String, Arc<Vec<u8>>>;
type TiledRenderKey = (MediaKey, u32, u32);
type PendingGpuDecodeList = Vec<(MediaKey, MediaCacheEpoch, Arc<image::RgbaImage>)>;

/// Thread-safe shared map of ephemeral in-memory media bytes for private tabs/windows.
pub type SharedPrivateBytes = Arc<RwLock<PrivateBytesMap>>;

/// Captures a detached point-in-time snapshot of `src` by cloning only the `String -> Arc<Vec<u8>>`
/// map handles when non-empty, so background offscreen screenshot workers never contend with or
/// race a concurrent `clear_private()` on the UI thread.
pub fn snapshot_shared_private_bytes(src: &SharedPrivateBytes) -> SharedPrivateBytes {
    let map = match src.read() {
        Ok(guard) if !guard.is_empty() => guard.clone(),
        _ => HashMap::new(),
    };
    Arc::new(RwLock::new(map))
}

/// Decoded RGBA8 pixel buffer (`width * height * 4` bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedRgbaBuffer {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
}

/// Single synchronous sub-`512k` (`<= 2048`px wide) physical-pixel RGBA tile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaTile {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
}

/// Physical-pixel resampled image partitioned into seamless edge-to-edge [`RgbaTile`]s.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TiledRgbaImage {
    pub physical_width: u32,
    pub physical_height: u32,
    pub tiles: Vec<RgbaTile>,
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
                rgba: Arc::new(img.as_raw().clone()),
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
                rgba: Arc::new(sub.into_raw()),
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
            rgba: Arc::new(rgba),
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
        rgba: Arc::new(resized.into_raw()),
    })
}

/// Decodes encoded image bytes (`PNG`, `JPEG`, `GIF`, `WebP`) in memory into a capped [`DecodedRgbaBuffer`].
pub fn load_capped_rgba_from_bytes(bytes: &[u8]) -> Option<DecodedRgbaBuffer> {
    let dyn_img = image::load_from_memory(bytes).ok()?;
    let rgba = dyn_img.into_rgba8();
    cap_rgba_buffer(rgba.width(), rgba.height(), rgba.into_raw())
}

/// Decodes an image file on disk into a size-capped [`DecodedRgbaBuffer`].
pub fn try_load_capped_rgba_from_path(path: &Path) -> Option<DecodedRgbaBuffer> {
    let dyn_img = image::open(path).ok()?;
    let rgba = dyn_img.into_rgba8();
    cap_rgba_buffer(rgba.width(), rgba.height(), rgba.into_raw())
}

/// Single decoded RGBA frame of a [`GifAnimation`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GifFrameRgba {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
    pub delay: Duration,
}

/// Toolkit-free decoded animated GIF sequence with pre-capped RGBA frame buffers.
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
    fn from_raw_frames(raw_frames: Vec<image::Frame>) -> Result<Self, String> {
        let mut frames = Vec::with_capacity(raw_frames.len());
        let mut total_duration = Duration::ZERO;

        for frame in raw_frames {
            let delay_ratio = frame.delay().numer_denom_ms();
            let delay_ms = if delay_ratio.1 == 0 || delay_ratio.0 == 0 {
                100
            } else {
                u64::from(delay_ratio.0) / u64::from(delay_ratio.1)
            };
            let delay = Duration::from_millis(delay_ms.max(20));
            total_duration += delay;

            let buffer = frame.into_buffer();
            let capped = cap_rgba_buffer(buffer.width(), buffer.height(), buffer.into_raw())
                .unwrap_or_else(|| DecodedRgbaBuffer {
                    width: 1,
                    height: 1,
                    rgba: Arc::new(vec![0, 0, 0, 0]),
                });
            frames.push(GifFrameRgba {
                width: capped.width,
                height: capped.height,
                rgba: capped.rgba,
                delay,
            });
        }

        if frames.is_empty() {
            return Err("No frames found in GIF".to_string());
        }

        Ok(Self {
            frames: Arc::new(frames),
            total_duration,
        })
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let cursor = Cursor::new(bytes);
        let decoder = GifDecoder::new(cursor).map_err(|e| e.to_string())?;
        let raw_frames = decoder
            .into_frames()
            .collect_frames()
            .map_err(|e| e.to_string())?;
        Self::from_raw_frames(raw_frames)
    }

    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let reader = BufReader::new(file);
        let decoder = GifDecoder::new(reader).map_err(|e| e.to_string())?;
        let raw_frames = decoder
            .into_frames()
            .collect_frames()
            .map_err(|e| e.to_string())?;
        Self::from_raw_frames(raw_frames)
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
        if self.key_epochs.len() >= MAX_CACHED_IMAGE_HANDLES * 2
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

struct PendingTiledJob {
    phys_w: u32,
    phys_h: u32,
    epoch: MediaCacheEpoch,
    ready_at: Instant,
}

enum WorkerJob {
    Tiled(MediaKey, PendingTiledJob),
    DirectGpu(MediaKey, MediaCacheEpoch),
}

#[derive(Default)]
struct WorkerQueue {
    tiled_order: VecDeque<MediaKey>,
    tiled_jobs: HashMap<MediaKey, PendingTiledJob>,
    direct_gpu_order: VecDeque<MediaKey>,
    direct_gpu_jobs: HashMap<MediaKey, MediaCacheEpoch>,
    active_tiled_keys: HashSet<MediaKey>,
    active_jobs: usize,
    shutdown: bool,
}

impl WorkerQueue {
    fn is_idle(&self) -> bool {
        self.tiled_jobs.is_empty() && self.direct_gpu_jobs.is_empty() && self.active_jobs == 0
    }

    fn enqueue_direct_gpu(&mut self, key: MediaKey, epoch: MediaCacheEpoch) {
        if self.direct_gpu_jobs.insert(key.clone(), epoch).is_none() {
            self.direct_gpu_order.push_back(key);
        }
    }

    fn enqueue_tiled(
        &mut self,
        key: MediaKey,
        phys_w: u32,
        phys_h: u32,
        epoch: MediaCacheEpoch,
        has_prior_tiled: bool,
    ) {
        let now = Instant::now();
        if let Some(existing) = self.tiled_jobs.get_mut(&key) {
            if existing.phys_w == phys_w && existing.phys_h == phys_h && existing.epoch == epoch {
                return;
            }
            existing.phys_w = phys_w;
            existing.phys_h = phys_h;
            existing.epoch = epoch;
            existing.ready_at = now + RESIZE_SETTLE_DEBOUNCE;
            return;
        }
        let was_resize = has_prior_tiled || self.active_tiled_keys.contains(&key);
        let ready_at = if was_resize {
            now + RESIZE_SETTLE_DEBOUNCE
        } else {
            now
        };
        self.tiled_jobs.insert(
            key.clone(),
            PendingTiledJob {
                phys_w,
                phys_h,
                epoch,
                ready_at,
            },
        );
        self.tiled_order.push_back(key);
    }

    fn remove_key(&mut self, key: &MediaKey) {
        self.tiled_jobs.remove(key);
        self.tiled_order.retain(|k| k != key);
        self.direct_gpu_jobs.remove(key);
        self.direct_gpu_order.retain(|k| k != key);
    }

    fn purge_private(&mut self, purged_keys: &HashSet<MediaKey>) {
        self.tiled_jobs
            .retain(|k, _| !k.is_ephemeral() && !purged_keys.contains(k));
        self.tiled_order
            .retain(|k| !k.is_ephemeral() && !purged_keys.contains(k));
        self.direct_gpu_jobs
            .retain(|k, _| !k.is_ephemeral() && !purged_keys.contains(k));
        self.direct_gpu_order
            .retain(|k| !k.is_ephemeral() && !purged_keys.contains(k));
    }

    fn clear_all(&mut self) {
        self.tiled_jobs.clear();
        self.tiled_order.clear();
        self.direct_gpu_jobs.clear();
        self.direct_gpu_order.clear();
    }

    fn pop_ready_job(&mut self, now: Instant) -> Option<WorkerJob> {
        while let Some(key) = self.direct_gpu_order.pop_front() {
            if let Some(epoch) = self.direct_gpu_jobs.remove(&key) {
                self.active_jobs = self.active_jobs.saturating_add(1);
                return Some(WorkerJob::DirectGpu(key, epoch));
            }
        }
        let len = self.tiled_order.len();
        for _ in 0..len {
            let key = self.tiled_order.pop_front()?;
            let Some(job) = self.tiled_jobs.remove(&key) else {
                continue;
            };
            if job.ready_at <= now && !self.active_tiled_keys.contains(&key) {
                self.active_jobs = self.active_jobs.saturating_add(1);
                self.active_tiled_keys.insert(key.clone());
                return Some(WorkerJob::Tiled(key, job));
            }
            self.tiled_jobs.insert(key.clone(), job);
            self.tiled_order.push_back(key);
        }
        None
    }

    fn next_wait_duration(&self, now: Instant) -> Option<Duration> {
        if !self.direct_gpu_jobs.is_empty() {
            return Some(Duration::ZERO);
        }
        self.tiled_jobs
            .iter()
            .filter(|(k, _)| !self.active_tiled_keys.contains(*k))
            .map(|(_, j)| j.ready_at.saturating_duration_since(now))
            .min()
    }
}

struct MediaStoreShared {
    epochs: RwLock<EpochTracker>,
    private_bytes: SharedPrivateBytes,
    preview_buffers: RwLock<HashMap<MediaKey, DecodedRgbaBuffer>>,
    full_dimensions: RwLock<HashMap<MediaKey, (u32, u32)>>,
    full_images: RwLock<HashMap<MediaKey, Arc<image::RgbaImage>>>,
    gifs: RwLock<HashMap<MediaKey, GifAnimation>>,
    private_gif_keys: RwLock<HashSet<MediaKey>>,
    pending_gpu_decodes: Mutex<PendingGpuDecodeList>,
    tiled_renders: RwLock<HashMap<TiledRenderKey, Arc<TiledRgbaImage>>>,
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
            preview_buffers: RwLock::new(HashMap::new()),
            full_dimensions: RwLock::new(HashMap::new()),
            full_images: RwLock::new(HashMap::new()),
            gifs: RwLock::new(HashMap::new()),
            private_gif_keys: RwLock::new(HashSet::new()),
            pending_gpu_decodes: Mutex::new(Vec::new()),
            tiled_renders: RwLock::new(HashMap::new()),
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

    fn evict_key_caches_under_epoch_write(&self, key: &MediaKey) {
        if let Ok(mut p_guard) = self.preview_buffers.write() {
            p_guard.remove(key);
        }
        if let Ok(mut dim_guard) = self.full_dimensions.write() {
            dim_guard.remove(key);
        }
        if let Ok(mut f_guard) = self.full_images.write() {
            f_guard.remove(key);
        }
        if let Ok(mut gif_guard) = self.gifs.write() {
            gif_guard.remove(key);
        }
        if let Ok(mut priv_gif_guard) = self.private_gif_keys.write() {
            priv_gif_guard.remove(key);
        }
        if let Ok(mut p_guard) = self.pending_gpu_decodes.lock() {
            p_guard.retain(|(k, _, _)| k != key);
        }
        if let Ok(mut t_guard) = self.tiled_renders.write() {
            t_guard.retain(|(k, _, _), _| k != key);
        }
        if let Ok(mut q) = self.queue.lock() {
            q.remove_key(key);
            if q.is_idle() && !self.has_inflight_decodes() {
                self.idle_condvar.notify_all();
            }
        }
    }

    fn lookup_cached_full_image(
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
        let cached = self
            .full_images
            .read()
            .ok()
            .and_then(|guard| guard.get(key).cloned());
        Ok(cached)
    }

    fn decode_or_get_full_image(
        &self,
        key: &MediaKey,
        expected_epoch: MediaCacheEpoch,
    ) -> Option<Arc<image::RgbaImage>> {
        let _decode_guard = loop {
            match self.lookup_cached_full_image(key, expected_epoch) {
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

        // Re-check after claiming `inflight_decodes` in case a sibling worker populated
        // `full_images` and released its guard right before we locked `inflight_decodes`.
        match self.lookup_cached_full_image(key, expected_epoch) {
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
                .and_then(|bytes| image::load_from_memory(&bytes).ok()),
            MediaKey::Disk(path) => image::open(path).ok(),
        }?;
        let rgba = decoded.into_rgba8();
        if rgba.width() == 0 || rgba.height() == 0 {
            return None;
        }
        let dims = (rgba.width(), rgba.height());
        let needs_preview = self
            .preview_buffers
            .read()
            .ok()
            .is_some_and(|g| !g.contains_key(key));
        let capped_opt = needs_preview
            .then(|| cap_rgba_buffer(dims.0, dims.1, rgba.as_raw().clone()))
            .flatten();
        let shared = Arc::new(rgba);

        let Ok(ep) = self.epochs.read() else {
            return None;
        };
        if !self.is_epoch_valid_under_lock(&ep, key, expected_epoch) {
            return None;
        }

        if let Ok(mut dim_guard) = self.full_dimensions.write() {
            if dim_guard.len() >= MAX_CACHED_IMAGE_HANDLES {
                dim_guard.clear();
            }
            dim_guard.insert(key.clone(), dims);
        }
        if let Some(capped) = capped_opt
            && let Ok(mut p_guard) = self.preview_buffers.write()
        {
            if p_guard.len() >= MAX_CACHED_IMAGE_HANDLES {
                p_guard.clear();
            }
            p_guard.insert(key.clone(), capped);
        }
        if let Ok(mut f_guard) = self.full_images.write() {
            if f_guard.len() >= MAX_CACHED_FULL_IMAGES {
                f_guard.clear();
            }
            f_guard.insert(key.clone(), Arc::clone(&shared));
        }
        Some(shared)
    }

    fn process_tiled_job(
        &self,
        key: MediaKey,
        phys_w: u32,
        phys_h: u32,
        expected_epoch: MediaCacheEpoch,
    ) {
        let cache_key = (key.clone(), phys_w, phys_h);
        if self
            .tiled_renders
            .read()
            .ok()
            .is_some_and(|g| g.contains_key(&cache_key))
        {
            return;
        }
        let Some(src) = self.decode_or_get_full_image(&key, expected_epoch) else {
            return;
        };
        let tiled = if src.width() == phys_w && src.height() == phys_h {
            slice_rgba_into_sync_tiles(&src)
        } else {
            let resampled = image::imageops::resize(
                &*src,
                phys_w,
                phys_h,
                image::imageops::FilterType::CatmullRom,
            );
            slice_rgba_into_sync_tiles(&resampled)
        };
        let shared = Arc::new(tiled);
        let inserted = if let Ok(ep) = self.epochs.read() {
            if self.is_epoch_valid_under_lock(&ep, &key, expected_epoch) {
                if let Ok(mut guard) = self.tiled_renders.write() {
                    if guard.len() >= MAX_CACHED_TILED_RENDERS {
                        guard.clear();
                    }
                    guard.insert(cache_key, shared);
                }
                true
            } else {
                false
            }
        } else {
            false
        };
        if inserted {
            self.completion_notify.notify_one();
        }
    }

    fn process_direct_gpu_job(&self, key: MediaKey, expected_epoch: MediaCacheEpoch) {
        let Some(src) = self.decode_or_get_full_image(&key, expected_epoch) else {
            return;
        };
        let queued = if let Ok(ep) = self.epochs.read() {
            if self.is_epoch_valid_under_lock(&ep, &key, expected_epoch) {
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
        if queued {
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
                .name(format!("bough-media-worker-{idx}"))
                .spawn(move || Self::worker_loop(shared))
            {
                handles.push(handle);
            }
        }
        *jh_guard = handles;
    }

    fn worker_loop(shared: Arc<MediaStoreShared>) {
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
                    if let Some(ready) = q.pop_ready_job(now) {
                        break ready;
                    }
                    if let Some(wait_dur) = q.next_wait_duration(now) {
                        match shared.condvar.wait_timeout(q, wait_dur) {
                            Ok((next_q, _)) => q = next_q,
                            Err(_) => return,
                        }
                    } else {
                        if q.is_idle() && !shared.has_inflight_decodes() {
                            shared.idle_condvar.notify_all();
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
                    shared.process_tiled_job(key.clone(), job.phys_w, job.phys_h, job.epoch);
                    Some(key)
                }
                WorkerJob::DirectGpu(key, epoch) => {
                    shared.process_direct_gpu_job(key, epoch);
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

/// Toolkit-independent media decoding, dimension probing, physical tile resampling, GIF animation,
/// and `PrivateTab` epoch-guarded cache store.
#[derive(Clone)]
pub struct MediaStore {
    owner: Arc<MediaWorkerOwner>,
    progressive_async: Arc<AtomicBool>,
    animation_start: Instant,
}

impl std::fmt::Debug for MediaStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = &self.owner.shared;
        let priv_len = s.private_bytes.read().ok().map(|g| g.len()).unwrap_or(0);
        let preview_len = s.preview_buffers.read().ok().map(|g| g.len()).unwrap_or(0);
        let full_len = s.full_images.read().ok().map(|g| g.len()).unwrap_or(0);
        let gifs_len = s.gifs.read().ok().map(|g| g.len()).unwrap_or(0);
        f.debug_struct("MediaStore")
            .field("private_bytes_len", &priv_len)
            .field("preview_buffers_len", &preview_len)
            .field("full_images_len", &full_len)
            .field("progressive_async", &self.is_progressive_async())
            .field("gifs_len", &gifs_len)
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
            animation_start: Instant::now(),
        }
    }

    /// Lightweight clone sharing the worker, static pixel caches, and GIF animations.
    pub fn shallow_static_clone(&self) -> Self {
        Self {
            owner: Arc::clone(&self.owner),
            progressive_async: Arc::clone(&self.progressive_async),
            animation_start: self.animation_start,
        }
    }

    pub fn is_progressive_async(&self) -> bool {
        self.progressive_async.load(Ordering::Acquire)
    }

    pub fn set_progressive_async(&self, enabled: bool) {
        self.progressive_async.store(enabled, Ordering::Release);
    }

    pub fn without_progressive_async(&self) -> Self {
        let mut cloned = self.shallow_static_clone();
        cloned.progressive_async = Arc::new(AtomicBool::new(false));
        cloned
    }

    /// Event-driven async notification handle signaled whenever a background decode or tile
    /// resample finishes on `"bough-media-worker"`.
    pub fn completion_notify(&self) -> Arc<tokio::sync::Notify> {
        Arc::clone(&self.owner.shared.completion_notify)
    }

    /// Blocks up to `timeout` until all queued and active background decode/resample jobs complete.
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

    /// Names of spawned background media worker threads (`bough-media-worker-0..N`).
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

    pub fn store_private_bytes(&self, key: &MediaKey, bytes: impl Into<Arc<Vec<u8>>>) {
        let Some(ephemeral_key) = key.as_ephemeral_key() else {
            return;
        };
        let s = &self.owner.shared;
        if let Ok(mut ep) = s.epochs.write() {
            ep.bump_key(key);
            if let Ok(mut guard) = s.private_bytes.write() {
                guard.insert(ephemeral_key.to_string(), bytes.into());
            }
            s.evict_key_caches_under_epoch_write(key);
        }
    }

    pub fn get_private_bytes(&self, key: &MediaKey) -> Option<Arc<Vec<u8>>> {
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

    pub fn invalidate_key(&self, key: impl Into<MediaKey>) {
        let key = key.into();
        let s = &self.owner.shared;
        if let Ok(mut ep) = s.epochs.write() {
            ep.bump_key(&key);
            s.evict_key_caches_under_epoch_write(&key);
        }
    }

    pub fn invalidate_handle(&self, key: impl Into<MediaKey>) {
        self.invalidate_key(key);
    }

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
        if let Ok(mut guard) = s.full_dimensions.write() {
            if guard.len() >= MAX_CACHED_IMAGE_HANDLES {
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
        if let Ok(guard) = s.full_images.read()
            && let Some(img) = guard.get(key)
        {
            let dims = (img.width(), img.height());
            if !self.cache_probed_dimensions(key, dims, epoch) {
                return None;
            }
            return (dims.0 > 1 || dims.1 > 1).then_some(dims);
        }

        let probed = match key {
            MediaKey::Disk(path) => {
                if let Ok(dims) = image::image_dimensions(path) {
                    Some(dims)
                } else if let Ok(file) = File::open(path) {
                    let reader = BufReader::new(file);
                    if let Some(dims) = image::ImageReader::new(reader)
                        .with_guessed_format()
                        .ok()
                        .and_then(|r| r.into_dimensions().ok())
                    {
                        Some(dims)
                    } else {
                        s.decode_or_get_full_image(key, epoch)
                            .map(|img| (img.width(), img.height()))
                    }
                } else {
                    None
                }
            }
            MediaKey::Ephemeral(_) => {
                let bytes = self.get_private_bytes(key)?;
                if let Some(dims) = image::ImageReader::new(Cursor::new(bytes.as_slice()))
                    .with_guessed_format()
                    .ok()
                    .and_then(|r| r.into_dimensions().ok())
                {
                    Some(dims)
                } else {
                    s.decode_or_get_full_image(key, epoch)
                        .map(|img| (img.width(), img.height()))
                }
            }
        }?;

        if !self.cache_probed_dimensions(key, probed, epoch) {
            return None;
        }
        (probed.0 > 1 || probed.1 > 1).then_some(probed)
    }

    /// Resolves uncapped `(width, height)` via lightweight header probing without decoding RGBA buffers.
    pub fn resolve_full_dimensions(&self, key: impl Into<MediaKey>) -> Option<(u32, u32)> {
        let key = key.into();
        self.probe_header_dimensions(&key)
    }

    /// Returns `true` if `key` refers to an available image with valid `(width, height)` dimensions.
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
        let guard = s.preview_buffers.read().ok()?;
        let existing = guard.get(key)?;
        (existing.width > 1 || existing.height > 1).then(|| (epoch, existing.clone()))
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
        if let Ok(mut guard) = s.preview_buffers.write() {
            if guard.len() >= MAX_CACHED_IMAGE_HANDLES {
                guard.clear();
            }
            guard.insert(key.clone(), decoded.clone());
        }
        Some((epoch, decoded))
    }

    pub fn resolve_preview_buffer(&self, key: impl Into<MediaKey>) -> Option<DecodedRgbaBuffer> {
        let key = key.into();
        self.resolve_preview_buffer_with_epoch(&key).map(|(_, b)| b)
    }

    pub fn resolve_full_image_with_epoch(
        &self,
        key: &MediaKey,
    ) -> Option<(MediaCacheEpoch, Arc<image::RgbaImage>)> {
        let epoch = self.current_epoch_for(key)?;
        let img = self.owner.shared.decode_or_get_full_image(key, epoch)?;
        Some((epoch, img))
    }

    pub fn enqueue_direct_gpu_decode(&self, key: MediaKey) {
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
            if let Ok(guard) = s.tiled_renders.read()
                && let Some(existing) = guard.get(&cache_key)
            {
                return Some((snap, Arc::clone(existing)));
            }
            snap
        };

        let src = s.decode_or_get_full_image(key, epoch)?;
        let tiled = if src.width() == phys_w && src.height() == phys_h {
            slice_rgba_into_sync_tiles(&src)
        } else {
            let resampled = image::imageops::resize(
                &*src,
                phys_w,
                phys_h,
                image::imageops::FilterType::CatmullRom,
            );
            slice_rgba_into_sync_tiles(&resampled)
        };
        let shared = Arc::new(tiled);
        let ep = s.epochs.read().ok()?;
        if !s.is_epoch_valid_under_lock(&ep, key, epoch) {
            return None;
        }
        if let Ok(mut guard) = s.tiled_renders.write() {
            if guard.len() >= MAX_CACHED_TILED_RENDERS {
                guard.clear();
            }
            guard.insert(cache_key, Arc::clone(&shared));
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
        let (epoch, has_prior_tiled) = {
            let ep = s.epochs.read().ok()?;
            if key.is_ephemeral() && !s.has_private_bytes(key) {
                return None;
            }
            let snap = ep.snapshot(key);
            let prior = if let Ok(guard) = s.tiled_renders.read() {
                if let Some(existing) = guard.get(&cache_key) {
                    return Some((snap, Arc::clone(existing)));
                }
                guard.keys().any(|(k, _, _)| k == key)
            } else {
                false
            };
            (snap, prior)
        };

        self.owner.ensure_spawned();
        if let Ok(mut q) = self.owner.shared.queue.lock()
            && !q.shutdown
        {
            q.enqueue_tiled(key.clone(), phys_w, phys_h, epoch, has_prior_tiled);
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

    pub fn has_cached_tiled_render(
        &self,
        key: &MediaKey,
        physical_w: u32,
        physical_h: u32,
    ) -> bool {
        let k = (key.clone(), physical_w.max(1), physical_h.max(1));
        self.owner
            .shared
            .tiled_renders
            .read()
            .ok()
            .is_some_and(|g| g.contains_key(&k))
    }

    pub fn cached_tiled_render_count_for(&self, key: &MediaKey) -> usize {
        self.owner
            .shared
            .tiled_renders
            .read()
            .ok()
            .map(|g| g.keys().filter(|(k, _, _)| k == key).count())
            .unwrap_or(0)
    }

    pub fn has_cached_full_media(&self, key: &MediaKey) -> bool {
        let s = &self.owner.shared;
        let in_full = s
            .full_images
            .read()
            .ok()
            .is_some_and(|g| g.contains_key(key));
        let in_tiled = s
            .tiled_renders
            .read()
            .ok()
            .is_some_and(|g| g.keys().any(|(k, _, _)| k == key));
        in_full || in_tiled
    }

    pub fn has_gifs(&self) -> bool {
        self.owner
            .shared
            .gifs
            .read()
            .ok()
            .is_some_and(|g| !g.is_empty())
    }

    pub fn gif_keys(&self) -> Vec<MediaKey> {
        self.owner
            .shared
            .gifs
            .read()
            .ok()
            .map(|g| g.keys().cloned().collect())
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
            .gifs
            .read()
            .ok()
            .and_then(|g| g.get(&key).cloned())
    }

    pub fn insert_gif(
        &self,
        key: impl Into<MediaKey>,
        animation: GifAnimation,
        is_private: bool,
    ) {
        let key = key.into();
        let s = &self.owner.shared;
        if (is_private || key.is_ephemeral())
            && let Ok(mut priv_guard) = s.private_gif_keys.write()
        {
            priv_guard.insert(key.clone());
        }
        if let Ok(mut gif_guard) = s.gifs.write() {
            gif_guard.insert(key, animation);
        }
    }

    pub fn ensure_gif(&self, key: impl Into<MediaKey>) -> Option<GifAnimation> {
        let key = key.into();
        let epoch = self.current_epoch_for(&key)?;
        let existing = self
            .owner
            .shared
            .gifs
            .read()
            .ok()
            .and_then(|g| g.get(&key).cloned());
        if let Some(anim) = existing {
            return Some(anim);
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

    /// Purges all ephemeral private media bytes, their decoded RGBA buffers, dimensions,
    /// full-resolution images, [`TiledRgbaImage`] tiles, and private GIF animations while
    /// bumping the global [`MediaCacheEpoch`] so any in-flight worker job or downstream GPU
    /// handle cache invalidates immediately.
    pub fn clear_private(&mut self) -> HashSet<MediaKey> {
        let s = &self.owner.shared;
        let mut purged_keys: HashSet<MediaKey> = s
            .private_gif_keys
            .write()
            .ok()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        if let Ok(mut ep) = s.epochs.write() {
            ep.bump_global();
            if let Ok(mut guard) = s.private_bytes.write() {
                for (k, _) in guard.drain() {
                    purged_keys.insert(MediaKey::Ephemeral(k));
                }
            }
            ep.key_epochs
                .retain(|key, _| !key.is_ephemeral() && !purged_keys.contains(key));
            if let Ok(mut p_guard) = s.preview_buffers.write() {
                p_guard.retain(|key, _| !key.is_ephemeral() && !purged_keys.contains(key));
            }
            if let Ok(mut dim_guard) = s.full_dimensions.write() {
                dim_guard.retain(|key, _| !key.is_ephemeral() && !purged_keys.contains(key));
            }
            if let Ok(mut f_guard) = s.full_images.write() {
                f_guard.retain(|key, _| !key.is_ephemeral() && !purged_keys.contains(key));
            }
            if let Ok(mut gif_guard) = s.gifs.write() {
                gif_guard.retain(|key, _| !key.is_ephemeral() && !purged_keys.contains(key));
            }
            if let Ok(mut g_guard) = s.pending_gpu_decodes.lock() {
                g_guard.retain(|(key, _, _)| !key.is_ephemeral() && !purged_keys.contains(key));
            }
            if let Ok(mut t_guard) = s.tiled_renders.write() {
                t_guard.retain(|(key, _, _), _| !key.is_ephemeral() && !purged_keys.contains(key));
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
            if let Ok(mut p_guard) = s.preview_buffers.write() {
                p_guard.clear();
            }
            if let Ok(mut dim_guard) = s.full_dimensions.write() {
                dim_guard.clear();
            }
            if let Ok(mut f_guard) = s.full_images.write() {
                f_guard.clear();
            }
            if let Ok(mut gif_guard) = s.gifs.write() {
                gif_guard.clear();
            }
            if let Ok(mut priv_gif_guard) = s.private_gif_keys.write() {
                priv_gif_guard.clear();
            }
            if let Ok(mut g_guard) = s.pending_gpu_decodes.lock() {
                g_guard.clear();
            }
            if let Ok(mut t_guard) = s.tiled_renders.write() {
                t_guard.clear();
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
    use bough_core::TestSandbox;
    use image::{ImageFormat, Rgba, RgbaImage};

    fn encode_solid_png(w: u32, h: u32, color: [u8; 4]) -> Vec<u8> {
        let img = RgbaImage::from_pixel(w, h, Rgba(color));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
            .expect("encode test png");
        out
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

        // Prepare one large ephemeral image and three disk images in TestSandbox.
        let blocked_ephem = MediaKey::ephemeral("blocked_worker_0.png");
        store.store_private_bytes(&blocked_ephem, encode_patterned_png(1024, 1024, 7));

        let mut disk_keys = Vec::new();
        for idx in 0..3u8 {
            let p = sandbox.join(format!("parallel_{idx}.png"));
            std::fs::write(&p, encode_solid_png(640, 480, [idx * 60 + 20, 120, 200, 255]))
                .expect("write disk png");
            disk_keys.push(MediaKey::from(p.as_path()));
        }

        // Enqueue `blocked_ephem` first (FIFO index 0), then hold a write guard on `shared_priv`
        // on a dedicated OS thread so the worker that pops `blocked_ephem` blocks deterministically
        // on `private_bytes.read()`. Sibling workers (`1..N`) must still decode all three `Disk`
        // keys concurrently without stalling!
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
            .map(|i| format!("bough-media-worker-{i}"))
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
                "Sibling media workers failed to complete disk decodes while worker 0 was blocked; completed {}/{}",
                completed_disk.len(),
                disk_keys.len()
            );
            let _ = tokio::time::timeout(deadline - now, notify.notified()).await;
        }
        assert_eq!(completed_disk.len(), disk_keys.len());

        // Release `blocked_ephem` and verify `wait_until_idle` drains the blocked worker cleanly.
        let _ = release_tx.send(());
        holder_thread.join().expect("join write guard holder");
        assert!(store.wait_for_background_idle(Duration::from_secs(5)));
        let remaining = store.drain_pending_gpu_decodes();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].0, blocked_ephem);
        assert_eq!((remaining[0].2.width(), remaining[0].2.height()), (1024, 1024));

        // Enqueue heavy multi-key work and drop `store` immediately without waiting:
        // `Drop` must join every `bough-media-worker-0..N` thread before returning, dropping
        // every worker's `Arc<MediaStoreShared>` so `shared_priv` strong_count is immediately 1.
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
            "All bough-media-worker-0..N threads must be joined before MediaStore::drop returns"
        );
    }

    #[test]
    fn test_per_key_inflight_decode_coalescing_shares_single_arc_and_cleans_up_on_invalid_decode() {
        use std::sync::Barrier;

        let sandbox = TestSandbox::new("media_store_decode_coalescing");
        let store = MediaStore::new();
        store.set_progressive_async(true);

        // 1. Corrupt / invalid image early-return must release the RAII in-flight guard cleanly
        // without stranding waiters or blocking `wait_until_idle`, and recover once valid bytes exist.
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

        // Replace corrupt file with valid PNG and evict key: decode must succeed immediately
        // (proving `bad_key` was removed from `inflight_decodes` on early return).
        std::fs::write(&bad_path, encode_solid_png(320, 240, [30, 180, 90, 255]))
            .expect("overwrite valid png");
        store.invalidate_key(&bad_key);
        let (_, recovered) = store
            .resolve_full_image_with_epoch(&bad_key)
            .expect("decode recovered png");
        assert_eq!((recovered.width(), recovered.height()), (320, 240));

        // 2. Concurrent DirectGpu + Tiled worker jobs + barrier-synchronized callers on the same
        // large patterned PNG must perform a single full-image decode and share the exact same Arc!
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

        assert!(
            Arc::ptr_eq(&arc_a, &arc_b),
            "Concurrent callers on the same MediaKey must coalesce onto the exact same Arc<RgbaImage>"
        );
        assert!(
            Arc::ptr_eq(&arc_a, arc_gpu),
            "DirectGpu worker job must share the exact same coalesced Arc<RgbaImage>"
        );
        assert!(
            Arc::ptr_eq(&arc_a, &arc_cached),
            "Cached full_images entry must match the coalesced Arc<RgbaImage>"
        );
        assert!(store.has_cached_tiled_render(&heavy_key, 1200, 900));

        // 3. Pure worker-to-worker contention: simultaneous DirectGpu + Tiled jobs enqueued for
        // the same uncached MediaKey across multiple keys must share the exact same Arc<RgbaImage>.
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
            assert!(
                Arc::ptr_eq(gpu_img, &cached_img),
                "Simultaneous Tiled + DirectGpu worker jobs for {k:?} must share a single decoded Arc<RgbaImage>"
            );
            assert!(store.has_cached_tiled_render(k, 700, 525));
        }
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

    #[test]
    fn test_multi_worker_epoch_safety_on_clear_private_and_evict_key_while_decodes_in_flight() {
        use std::sync::Barrier;

        let sandbox = TestSandbox::new("media_store_multi_worker_epoch_safety");
        let mut store = MediaStore::new();
        store.set_progressive_async(true);

        // 1. Multi-worker `clear_private()` while 6 private keys (DirectGpu + Tiled + sync preview)
        // are actively decoding across the worker pool: zero private pixels or metadata may survive
        // in any cache or return after `clear_private()`.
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
            // Let workers and `resolve_preview_buffer` enter active PNG decompression before purge
            std::thread::sleep(Duration::from_millis(3));
            let purged = store.clear_private();
            assert_eq!(purged.len(), priv_keys.len());

            reader_handle.join().expect("join preview reader")
        });

        assert!(
            in_flight_preview.is_none(),
            "In-flight preview decode invalidated by clear_private() must return None rather than leaking purged private pixels"
        );
        assert!(store.wait_for_background_idle(Duration::from_secs(10)));
        assert!(
            store.drain_pending_gpu_decodes().is_empty(),
            "Zero stale private DirectGpu decodes may enter pending_gpu_decodes after clear_private()"
        );
        for k in &priv_keys {
            assert!(!store.has_private_bytes(k));
            assert!(!store.has_cached_full_media(k));
            assert_eq!(store.cached_tiled_render_count_for(k), 0);
            assert!(store.peek_preview_buffer(k).is_none());
            assert_eq!(store.resolve_full_dimensions(k), None);
        }

        // 2. Multi-worker `evict_key()` while stale RED DirectGpu + Tiled decodes are in flight,
        // immediately followed by atomic replacement with GREEN and re-enqueue:
        // stale RED decodes must be discarded and coalesced waiters/new jobs must resolve GREEN.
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

        // Launch stale RED DirectGpu + Tiled jobs across workers
        store.enqueue_direct_gpu_decode(disk_key.clone());
        let _ = store.peek_or_enqueue_tiled_rgba(&disk_key, 800, 600);
        std::thread::sleep(Duration::from_millis(2));

        // Atomically replace file on disk with GREEN, evict stale key epoch, and enqueue fresh jobs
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
        assert!(
            px_gpu[1] >= 220 && px_gpu[0] < 40,
            "DirectGpu decode after evict_key() must contain fresh GREEN pixels, got {px_gpu:?}"
        );

        let (_, full_img) = store
            .resolve_full_image_with_epoch(&disk_key)
            .expect("fresh full image");
        assert!(Arc::ptr_eq(got_gpu_img, &full_img));

        let tiled = store
            .peek_or_enqueue_tiled_rgba(&disk_key, 800, 600)
            .expect("fresh cached 800x600 tiles");
        let tile0_px = &tiled.tiles[0].rgba[0..4];
        assert!(
            tile0_px[1] >= 200 && tile0_px[0] < 50,
            "Tiled render after evict_key() must contain fresh GREEN pixels, got {tile0_px:?}"
        );
    }
}
