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
            if job.ready_at <= now {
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
            .values()
            .map(|j| j.ready_at.saturating_duration_since(now))
            .min()
    }
}

struct MediaStoreShared {
    epochs: RwLock<EpochTracker>,
    private_bytes: SharedPrivateBytes,
    preview_buffers: RwLock<HashMap<MediaKey, DecodedRgbaBuffer>>,
    full_dimensions: RwLock<HashMap<MediaKey, (u32, u32)>>,
    full_images: RwLock<HashMap<MediaKey, Arc<image::RgbaImage>>>,
    pending_gpu_decodes: Mutex<PendingGpuDecodeList>,
    tiled_renders: RwLock<HashMap<TiledRenderKey, Arc<TiledRgbaImage>>>,
    queue: Mutex<WorkerQueue>,
    condvar: Condvar,
    idle_condvar: Condvar,
    completion_notify: Arc<tokio::sync::Notify>,
}

impl MediaStoreShared {
    fn new(private_bytes: SharedPrivateBytes) -> Self {
        Self {
            epochs: RwLock::new(EpochTracker::default()),
            private_bytes,
            preview_buffers: RwLock::new(HashMap::new()),
            full_dimensions: RwLock::new(HashMap::new()),
            full_images: RwLock::new(HashMap::new()),
            pending_gpu_decodes: Mutex::new(Vec::new()),
            tiled_renders: RwLock::new(HashMap::new()),
            queue: Mutex::new(WorkerQueue::default()),
            condvar: Condvar::new(),
            idle_condvar: Condvar::new(),
            completion_notify: Arc::new(tokio::sync::Notify::new()),
        }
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
        if let Ok(mut p_guard) = self.pending_gpu_decodes.lock() {
            p_guard.retain(|(k, _, _)| k != key);
        }
        if let Ok(mut t_guard) = self.tiled_renders.write() {
            t_guard.retain(|(k, _, _), _| k != key);
        }
        if let Ok(mut q) = self.queue.lock() {
            q.remove_key(key);
            if q.is_idle() {
                self.idle_condvar.notify_all();
            }
        }
    }

    fn decode_or_get_full_image(
        &self,
        key: &MediaKey,
        expected_epoch: MediaCacheEpoch,
    ) -> Option<Arc<image::RgbaImage>> {
        if let Ok(ep) = self.epochs.read() {
            if !self.is_epoch_valid_under_lock(&ep, key, expected_epoch) {
                return None;
            }
            if let Ok(guard) = self.full_images.read()
                && let Some(existing) = guard.get(key)
            {
                return Some(Arc::clone(existing));
            }
        } else {
            return None;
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
    join_handle: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl MediaWorkerOwner {
    fn new(private_bytes: SharedPrivateBytes) -> Self {
        Self {
            shared: Arc::new(MediaStoreShared::new(private_bytes)),
            join_handle: Mutex::new(None),
        }
    }

    fn ensure_spawned(&self) {
        let Ok(mut jh_guard) = self.join_handle.lock() else {
            return;
        };
        if jh_guard.is_some() {
            return;
        }
        let shared = Arc::clone(&self.shared);
        if let Ok(handle) = std::thread::Builder::new()
            .name("bough-media-worker".to_string())
            .spawn(move || Self::worker_loop(shared))
        {
            *jh_guard = Some(handle);
        }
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
                        shared.idle_condvar.notify_all();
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
                if q.is_idle() {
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
        self.shared.idle_condvar.notify_all();
        if let Ok(mut jh_guard) = self.join_handle.lock()
            && let Some(jh) = jh_guard.take()
            && jh.thread().id() != std::thread::current().id()
        {
            let _ = jh.join();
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
    gifs: HashMap<MediaKey, GifAnimation>,
    private_gif_keys: HashSet<MediaKey>,
    animation_start: Instant,
}

impl std::fmt::Debug for MediaStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = &self.owner.shared;
        let priv_len = s.private_bytes.read().ok().map(|g| g.len()).unwrap_or(0);
        let preview_len = s.preview_buffers.read().ok().map(|g| g.len()).unwrap_or(0);
        let full_len = s.full_images.read().ok().map(|g| g.len()).unwrap_or(0);
        f.debug_struct("MediaStore")
            .field("private_bytes_len", &priv_len)
            .field("preview_buffers_len", &preview_len)
            .field("full_images_len", &full_len)
            .field("progressive_async", &self.is_progressive_async())
            .field("gifs_len", &self.gifs.len())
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
            gifs: HashMap::new(),
            private_gif_keys: HashSet::new(),
            animation_start: Instant::now(),
        }
    }

    /// Lightweight clone sharing the worker and static pixel caches while omitting cloned GIF maps.
    pub fn shallow_static_clone(&self) -> Self {
        Self {
            owner: Arc::clone(&self.owner),
            progressive_async: Arc::clone(&self.progressive_async),
            gifs: HashMap::new(),
            private_gif_keys: HashSet::new(),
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
        let has_worker = self
            .owner
            .join_handle
            .lock()
            .ok()
            .is_some_and(|g| g.is_some());
        if !has_worker {
            return true;
        }
        let s = &self.owner.shared;
        let deadline = Instant::now() + timeout;
        let Ok(mut q) = s.queue.lock() else {
            return false;
        };
        while !q.is_idle() && !q.shutdown {
            let now = Instant::now();
            let Some(remaining) = deadline.checked_duration_since(now) else {
                return false;
            };
            match s.idle_condvar.wait_timeout(q, remaining) {
                Ok((next_q, timeout_res)) => {
                    q = next_q;
                    if timeout_res.timed_out() && !q.is_idle() {
                        return false;
                    }
                }
                Err(_) => return false,
            }
        }
        true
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
    ) {
        if dims.0 == 0 || dims.1 == 0 {
            return;
        }
        let s = &self.owner.shared;
        if let Ok(ep) = s.epochs.read()
            && s.is_epoch_valid_under_lock(&ep, key, expected_epoch)
            && let Ok(mut guard) = s.full_dimensions.write()
        {
            if guard.len() >= MAX_CACHED_IMAGE_HANDLES {
                guard.clear();
            }
            guard.insert(key.clone(), dims);
        }
    }

    fn probe_header_dimensions(&self, key: &MediaKey) -> Option<(u32, u32)> {
        let s = &self.owner.shared;
        if let Ok(guard) = s.full_dimensions.read()
            && let Some(&dims) = guard.get(key)
        {
            return (dims.0 > 1 || dims.1 > 1).then_some(dims);
        }
        let epoch = self.current_epoch_for(key)?;
        if let Ok(guard) = s.full_images.read()
            && let Some(img) = guard.get(key)
        {
            let dims = (img.width(), img.height());
            self.cache_probed_dimensions(key, dims, epoch);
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

        self.cache_probed_dimensions(key, probed, epoch);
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
        let epoch = self.current_epoch_for(key)?;
        let guard = self.owner.shared.preview_buffers.read().ok()?;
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
        if let Ok(ep) = s.epochs.read()
            && s.is_epoch_valid_under_lock(&ep, key, epoch)
            && let Ok(mut guard) = s.preview_buffers.write()
        {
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
        let epoch = self.current_epoch_for(key)?;
        let phys_w = target_physical_w.max(1);
        let phys_h = target_physical_h.max(1);
        let cache_key = (key.clone(), phys_w, phys_h);
        if let Ok(guard) = self.owner.shared.tiled_renders.read()
            && let Some(existing) = guard.get(&cache_key)
        {
            return Some((epoch, Arc::clone(existing)));
        }

        let src = self.owner.shared.decode_or_get_full_image(key, epoch)?;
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
        let s = &self.owner.shared;
        if let Ok(ep) = s.epochs.read()
            && s.is_epoch_valid_under_lock(&ep, key, epoch)
            && let Ok(mut guard) = s.tiled_renders.write()
        {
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
        let epoch = self.current_epoch_for(key)?;
        let phys_w = target_physical_w.max(1);
        let phys_h = target_physical_h.max(1);
        let cache_key = (key.clone(), phys_w, phys_h);
        let has_prior_tiled = if let Ok(guard) = self.owner.shared.tiled_renders.read() {
            if let Some(existing) = guard.get(&cache_key) {
                return Some((epoch, Arc::clone(existing)));
            }
            guard.keys().any(|(k, _, _)| k == key)
        } else {
            false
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

    pub fn gifs(&self) -> &HashMap<MediaKey, GifAnimation> {
        &self.gifs
    }

    pub fn gifs_mut(&mut self) -> &mut HashMap<MediaKey, GifAnimation> {
        &mut self.gifs
    }

    pub fn get_gif(&self, key: impl Into<MediaKey>) -> Option<&GifAnimation> {
        let key = key.into();
        self.gifs.get(&key)
    }

    pub fn insert_gif(
        &mut self,
        key: impl Into<MediaKey>,
        animation: GifAnimation,
        is_private: bool,
    ) {
        let key = key.into();
        if is_private || key.is_ephemeral() {
            self.private_gif_keys.insert(key.clone());
        }
        self.gifs.insert(key, animation);
    }

    pub fn ensure_gif(&mut self, key: impl Into<MediaKey>) -> Option<&GifAnimation> {
        let key = key.into();
        if !self.gifs.contains_key(&key) {
            let loaded = match &key {
                MediaKey::Ephemeral(_) => self
                    .get_private_bytes(&key)
                    .and_then(|bytes| GifAnimation::from_bytes(&bytes).ok())
                    .map(|anim| (anim, true)),
                MediaKey::Disk(path) => GifAnimation::load_from_file(path)
                    .ok()
                    .map(|anim| (anim, false)),
            };
            if let Some((anim, is_priv)) = loaded {
                if is_priv {
                    self.private_gif_keys.insert(key.clone());
                }
                self.gifs.insert(key.clone(), anim);
            }
        }
        self.gifs.get(&key)
    }

    /// Purges all ephemeral private media bytes, their decoded RGBA buffers, dimensions,
    /// full-resolution images, [`TiledRgbaImage`] tiles, and private GIF animations while
    /// bumping the global [`MediaCacheEpoch`] so any in-flight worker job or downstream GPU
    /// handle cache invalidates immediately.
    pub fn clear_private(&mut self) -> HashSet<MediaKey> {
        let s = &self.owner.shared;
        let mut purged_keys: HashSet<MediaKey> = std::mem::take(&mut self.private_gif_keys);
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
            if let Ok(mut g_guard) = s.pending_gpu_decodes.lock() {
                g_guard.retain(|(key, _, _)| !key.is_ephemeral() && !purged_keys.contains(key));
            }
            if let Ok(mut t_guard) = s.tiled_renders.write() {
                t_guard.retain(|(key, _, _), _| !key.is_ephemeral() && !purged_keys.contains(key));
            }
            if let Ok(mut q) = s.queue.lock() {
                q.purge_private(&purged_keys);
                if q.is_idle() {
                    s.idle_condvar.notify_all();
                }
            }
        }
        self.gifs
            .retain(|key, _| !key.is_ephemeral() && !purged_keys.contains(key));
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
            if let Ok(mut g_guard) = s.pending_gpu_decodes.lock() {
                g_guard.clear();
            }
            if let Ok(mut t_guard) = s.tiled_renders.write() {
                t_guard.clear();
            }
            if let Ok(mut q) = s.queue.lock() {
                q.clear_all();
                if q.is_idle() {
                    s.idle_condvar.notify_all();
                }
            }
        }
        self.gifs.clear();
        self.private_gif_keys.clear();
    }
}
