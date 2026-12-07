use std::path::{Path, PathBuf};
use std::sync::Arc;

use scry_core::{CardMediaTileKind, MediaKey};

type LightboxFetchFuture =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<u8>, String>> + Send + 'static>>;
type LightboxFetchFn = dyn Fn() -> LightboxFetchFuture + Send + Sync;

/// Boxed async fetcher supplied by a plugin to download and verify the full-resolution original
/// media bytes for a [`MediaLightboxItem`] on demand when not yet cached locally.
#[derive(Clone)]
pub struct LightboxOriginalFetcher(Arc<LightboxFetchFn>);

impl LightboxOriginalFetcher {
    pub fn new<F, Fut>(f: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Result<Vec<u8>, String>> + Send + 'static,
    {
        Self(Arc::new(move || Box::pin(f())))
    }

    pub fn fetch(&self) -> LightboxFetchFuture {
        (self.0)()
    }
}

impl std::fmt::Debug for LightboxOriginalFetcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LightboxOriginalFetcher(..)")
    }
}

impl PartialEq for LightboxOriginalFetcher {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for LightboxOriginalFetcher {}

use crate::rolling_cache::{
    sanitize_saved_media_filename, write_saved_media_to_path, write_saved_media_unique,
};
use crate::router::RuntimeRouter;
use crate::settings_controller::{SettingsPickerKind, SettingsPluginHost};
use crate::shell_core::{HostEffects, RuntimeWindowId, ShellCore, resolve_target_window};

/// Lightweight metadata for a single media slide in [`MediaLightboxState`].
/// Holds only [`MediaKey`] references so `scry-iced` and `scry-egui` reuse decoded GPU textures
/// and private RAM bytes from the existing [`crate::MediaStore`] with zero extra background caches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaLightboxItem {
    pub media_key: MediaKey,
    pub fallback_thumbnail: Option<MediaKey>,
    pub kind: CardMediaTileKind,
    pub title: String,
    pub subtitle: String,
    pub suggested_filename: String,
    pub external_url: Option<String>,
    pub natural_dims: Option<(u32, u32)>,
    pub original_fetcher: Option<LightboxOriginalFetcher>,
}

/// Request emitted by any plugin (`PluginOutcome::with_open_lightbox`) or `UnifiedFeed` to open
/// the shared in-window [`MediaLightboxState`] overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaLightboxRequest {
    pub items: Vec<MediaLightboxItem>,
    pub initial_index: usize,
    pub is_private: bool,
}

/// Zoom mode for the active [`MediaLightboxItem`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MediaLightboxZoom {
    /// Scales image proportionally to fit inside the available viewport.
    #[default]
    Fit,
    /// Renders image at 1:1 natural pixel resolution inside a scrollable viewport.
    Actual,
    /// Explicit zoom percentage (`25..=400`, stepped in 25% increments).
    Custom(u16),
}

impl MediaLightboxZoom {
    pub const MIN_PERCENT: u16 = 25;
    pub const MAX_PERCENT: u16 = 400;
    pub const STEP_PERCENT: u16 = 25;

    pub fn toggle_fit_actual(self) -> Self {
        match self {
            Self::Fit => Self::Actual,
            Self::Actual | Self::Custom(_) => Self::Fit,
        }
    }

    pub fn step_in(self) -> Self {
        let cur = match self {
            Self::Fit | Self::Actual => 100,
            Self::Custom(p) => p,
        };
        let next = cur.saturating_add(Self::STEP_PERCENT).min(Self::MAX_PERCENT);
        if next == 100 {
            Self::Actual
        } else {
            Self::Custom(next)
        }
    }

    pub fn step_out(self) -> Self {
        let cur = match self {
            Self::Fit | Self::Actual => 100,
            Self::Custom(p) => p,
        };
        let next = cur.saturating_sub(Self::STEP_PERCENT).max(Self::MIN_PERCENT);
        if next == 100 {
            Self::Actual
        } else {
            Self::Custom(next)
        }
    }

    pub fn scale_factor(self) -> Option<f32> {
        match self {
            Self::Fit => None,
            Self::Actual => Some(1.0),
            Self::Custom(pct) => Some(f32::from(pct.clamp(Self::MIN_PERCENT, Self::MAX_PERCENT)) / 100.0),
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Fit => "Fit".to_string(),
            Self::Actual => "1:1".to_string(),
            Self::Custom(pct) => format!("{pct}%"),
        }
    }
}

/// User actions for the shared [`MediaLightboxState`] overlay across `scry-iced` and `scry-egui`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaLightboxAction {
    Close,
    Next,
    Prev,
    JumpTo(usize),
    ToggleZoom,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    SaveQuick,
    SaveAs,
    OpenExternalVideo,
}

/// Toolkit-free `ShellCore` state for the in-window full-viewport `MediaLightbox` overlay.
#[derive(Debug, Clone, Default)]
pub struct MediaLightboxState {
    pub is_open: bool,
    pub window_id: Option<RuntimeWindowId>,
    pub items: Vec<MediaLightboxItem>,
    pub index: usize,
    pub zoom: MediaLightboxZoom,
    pub is_private: bool,
    pub status_message: Option<String>,
    pub is_loading_original: bool,
    pub load_gen: u64,
    pub save_gen: u64,
}

impl MediaLightboxState {
    pub fn current_item(&self) -> Option<&MediaLightboxItem> {
        self.items.get(self.index)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

enum LightboxSaveDest {
    UniqueInDir { save_dir: PathBuf, filename: String },
    ExplicitPath(PathBuf),
}

fn infer_media_extension(item: &MediaLightboxItem) -> &str {
    if let Some(ext) = Path::new(&item.suggested_filename)
        .extension()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
    {
        return ext;
    }
    if let MediaKey::Disk(p) = &item.media_key
        && let Some(ext) = p.extension().and_then(|s| s.to_str()).filter(|s| !s.is_empty())
    {
        return ext;
    }
    match item.kind {
        CardMediaTileKind::Video => "mp4",
        CardMediaTileKind::Gif => "gif",
        CardMediaTileKind::Image => "png",
    }
}

impl<R> ShellCore<R>
where
    R: AsRef<RuntimeRouter> + AsMut<RuntimeRouter> + SettingsPluginHost,
{
    /// Read-only view of the active `MediaLightbox` overlay state.
    pub fn media_lightbox(&self) -> &MediaLightboxState {
        &self.media_lightbox
    }

    /// Opens the shared `MediaLightbox` overlay for `req`.
    /// When `req` contains a single `Video` item, delegates playback immediately to the external
    /// media player per `GLOSSARY.md` (`MediaLightbox`) instead of opening a static image overlay.
    pub(super) fn open_media_lightbox_internal(
        &mut self,
        window_id: Option<RuntimeWindowId>,
        req: MediaLightboxRequest,
    ) -> HostEffects {
        if req.items.is_empty() {
            return HostEffects::none();
        }
        let Some(wid) = resolve_target_window(&self.workspace, window_id) else {
            return HostEffects::none();
        };
        let initial_index = req.initial_index.min(req.items.len().saturating_sub(1));

        // Single-video request: delegate directly to external media player.
        if req.items.len() == 1 && req.items[0].kind == CardMediaTileKind::Video {
            let item = req.items[0].clone();
            self.open_lightbox_video_external(&item);
            return HostEffects::none();
        }

        // Close any currently active exclusive modal (e.g., QuickSwitcher) so modals never stack.
        let mut fx = self.close_active_modal_internal();

        self.active_modal = crate::shell_core::ActiveModal::MediaLightbox(wid);
        self.media_lightbox.is_open = true;
        self.media_lightbox.window_id = Some(wid);
        self.media_lightbox.items = req.items;
        self.media_lightbox.index = initial_index;
        self.media_lightbox.zoom = MediaLightboxZoom::Fit;
        self.media_lightbox.is_private = req.is_private;
        self.media_lightbox.status_message = None;
        self.media_lightbox.is_loading_original = false;
        fx.merge(self.ensure_current_lightbox_original_loaded());
        fx
    }

    /// Closes the `MediaLightbox` overlay and releases its lightweight metadata list immediately.
    pub(super) fn close_media_lightbox_internal(&mut self) -> HostEffects {
        if matches!(self.active_modal, crate::shell_core::ActiveModal::MediaLightbox(_)) {
            self.active_modal = crate::shell_core::ActiveModal::None;
        }
        self.media_lightbox.is_open = false;
        self.media_lightbox.window_id = None;
        self.media_lightbox.items.clear();
        self.media_lightbox.index = 0;
        self.media_lightbox.zoom = MediaLightboxZoom::Fit;
        self.media_lightbox.is_private = false;
        self.media_lightbox.status_message = None;
        self.media_lightbox.is_loading_original = false;
        self.media_lightbox.load_gen = self.media_lightbox.load_gen.wrapping_add(1);
        self.media_lightbox.save_gen = self.media_lightbox.save_gen.wrapping_add(1);
        HostEffects::none()
    }

    /// Handles an interactive [`MediaLightboxAction`] from keyboard or toolbar controls.
    pub(super) fn handle_media_lightbox_action(
        &mut self,
        _window_id: Option<RuntimeWindowId>,
        action: MediaLightboxAction,
    ) -> HostEffects {
        if !self.media_lightbox.is_open {
            return HostEffects::none();
        }
        match action {
            MediaLightboxAction::Close => self.close_media_lightbox_internal(),
            MediaLightboxAction::Next => {
                let len = self.media_lightbox.items.len();
                if len > 1 {
                    self.media_lightbox.index = (self.media_lightbox.index + 1) % len;
                    self.media_lightbox.zoom = MediaLightboxZoom::Fit;
                    self.media_lightbox.status_message = None;
                    return self.ensure_current_lightbox_original_loaded();
                }
                HostEffects::none()
            }
            MediaLightboxAction::Prev => {
                let len = self.media_lightbox.items.len();
                if len > 1 {
                    self.media_lightbox.index = (self.media_lightbox.index + len - 1) % len;
                    self.media_lightbox.zoom = MediaLightboxZoom::Fit;
                    self.media_lightbox.status_message = None;
                    return self.ensure_current_lightbox_original_loaded();
                }
                HostEffects::none()
            }
            MediaLightboxAction::JumpTo(idx) => {
                if idx < self.media_lightbox.items.len() {
                    self.media_lightbox.index = idx;
                    self.media_lightbox.zoom = MediaLightboxZoom::Fit;
                    self.media_lightbox.status_message = None;
                    return self.ensure_current_lightbox_original_loaded();
                }
                HostEffects::none()
            }
            MediaLightboxAction::ToggleZoom => {
                if self
                    .media_lightbox
                    .current_item()
                    .is_some_and(|it| it.kind != CardMediaTileKind::Video)
                {
                    self.media_lightbox.zoom = self.media_lightbox.zoom.toggle_fit_actual();
                }
                HostEffects::none()
            }
            MediaLightboxAction::ZoomIn => {
                if self
                    .media_lightbox
                    .current_item()
                    .is_some_and(|it| it.kind != CardMediaTileKind::Video)
                {
                    self.media_lightbox.zoom = self.media_lightbox.zoom.step_in();
                }
                HostEffects::none()
            }
            MediaLightboxAction::ZoomOut => {
                if self
                    .media_lightbox
                    .current_item()
                    .is_some_and(|it| it.kind != CardMediaTileKind::Video)
                {
                    self.media_lightbox.zoom = self.media_lightbox.zoom.step_out();
                }
                HostEffects::none()
            }
            MediaLightboxAction::ResetZoom => {
                self.media_lightbox.zoom = MediaLightboxZoom::Fit;
                HostEffects::none()
            }
            MediaLightboxAction::SaveQuick => {
                let Some(item) = self.media_lightbox.current_item().cloned() else {
                    return HostEffects::none();
                };
                let save_dir = self
                    .settings
                    .profile()
                    .effective_saved_media_dir(&self.settings);
                let raw_name = if item.suggested_filename.trim().is_empty() {
                    format!("media.{}", infer_media_extension(&item))
                } else {
                    item.suggested_filename.clone()
                };
                let filename = sanitize_saved_media_filename(&raw_name);
                self.spawn_lightbox_save_task(&item, LightboxSaveDest::UniqueInDir { save_dir, filename })
            }
            MediaLightboxAction::SaveAs => {
                let Some(item) = self.media_lightbox.current_item().cloned() else {
                    return HostEffects::none();
                };
                let save_dir = self
                    .settings
                    .profile()
                    .effective_saved_media_dir(&self.settings);
                let raw_name = if item.suggested_filename.trim().is_empty() {
                    format!("media.{}", infer_media_extension(&item))
                } else {
                    item.suggested_filename.clone()
                };
                let filename = sanitize_saved_media_filename(&raw_name);
                let default_path = save_dir.join(&filename);
                if self.settings.profile().is_sandboxed || !self.capabilities.native_file_dialogs {
                    return self.handle_media_lightbox_save_as_picked(Some(default_path));
                }
                let mut fx = HostEffects::none();
                fx.settings_pickers
                    .push(SettingsPickerKind::SaveLightboxMediaAs { default_path });
                fx
            }
            MediaLightboxAction::OpenExternalVideo => {
                if let Some(item) = self.media_lightbox.current_item().cloned() {
                    if self.open_lightbox_video_external(&item) {
                        self.media_lightbox.status_message =
                            Some("Opened in external media player".to_string());
                    } else {
                        self.media_lightbox.status_message =
                            Some("No playable video source available".to_string());
                    }
                }
                HostEffects::none()
            }
        }
    }

    /// Completes a native Save Media As… dialog triggered from the `MediaLightbox` overlay.
    pub(super) fn handle_media_lightbox_save_as_picked(
        &mut self,
        path: Option<PathBuf>,
    ) -> HostEffects {
        let Some(dest) = path else {
            return HostEffects::none();
        };
        let Some(item) = self.media_lightbox.current_item().cloned() else {
            return HostEffects::none();
        };
        self.spawn_lightbox_save_task(&item, LightboxSaveDest::ExplicitPath(dest))
    }

    /// If the currently focused lightbox slide is an `Image` or `Gif` whose full-resolution
    /// original `media_key` is not yet cached locally and carries a plugin `original_fetcher`,
    /// spawns an off-thread download via `HostEffects::shell_tasks` so the lightbox upgrades
    /// seamlessly from `fallback_thumbnail` to the crisp full-resolution original.
    pub(super) fn ensure_current_lightbox_original_loaded(&mut self) -> HostEffects {
        self.media_lightbox.is_loading_original = false;
        let slide_index = self.media_lightbox.index;
        let Some(item) = self.media_lightbox.items.get(slide_index).cloned() else {
            return HostEffects::none();
        };
        if item.kind == CardMediaTileKind::Video {
            return HostEffects::none();
        }
        let already_available = match &item.media_key {
            MediaKey::Disk(p) => p.is_file(),
            MediaKey::Ephemeral(_) => self.media.has_private_bytes(&item.media_key),
        };
        if already_available {
            return HostEffects::none();
        }
        let Some(fetcher) = item.original_fetcher.clone() else {
            return HostEffects::none();
        };
        self.media_lightbox.load_gen = self.media_lightbox.load_gen.wrapping_add(1);
        let request_gen = self.media_lightbox.load_gen;
        self.media_lightbox.is_loading_original = true;
        self.media_lightbox.status_message = Some("Loading original…".to_string());
        let target_key = item.media_key.clone();
        let is_private = self.media_lightbox.is_private;

        let mut fx = HostEffects::none();
        fx.shell_tasks.push(Box::pin(async move {
            let result = match fetcher.fetch().await {
                Ok(bytes) => {
                    if let MediaKey::Disk(ref dest) = target_key
                        && !is_private
                    {
                        let dest_clone = dest.clone();
                        let bytes_clone = bytes.clone();
                        let write_res = match tokio::runtime::Handle::try_current() {
                            Ok(h) => match h
                                .spawn_blocking(move || {
                                    crate::verified_io::write_atomic_0600(&dest_clone, &bytes_clone)
                                })
                                .await
                            {
                                Ok(r) => r,
                                Err(e) => Err(format!("Write task failed: {e}")),
                            },
                            Err(_) => crate::verified_io::write_atomic_0600(&dest_clone, &bytes_clone),
                        };
                        match write_res {
                            Ok(()) => Ok((target_key, None)),
                            Err(err) => Err(err),
                        }
                    } else {
                        Ok((target_key, Some(bytes)))
                    }
                }
                Err(err) => Err(err),
            };
            crate::shell_core::ShellAction::MediaLightboxOriginalLoaded {
                request_gen,
                slide_index,
                result,
            }
        }));
        fx
    }

    pub(super) fn handle_media_lightbox_original_loaded(
        &mut self,
        request_gen: u64,
        slide_index: usize,
        result: Result<(MediaKey, Option<Vec<u8>>), String>,
    ) -> HostEffects {
        if let Ok((ref key, ref opt_bytes)) = result {
            self.media.invalidate_key(key.clone());
            if let Some(bytes) = opt_bytes {
                self.media.store_private_bytes(key, bytes.clone());
            }
        }
        if request_gen != self.media_lightbox.load_gen || !self.media_lightbox.is_open {
            return HostEffects::none();
        }
        self.media_lightbox.is_loading_original = false;
        match result {
            Ok((key, _)) => {
                if let Some(item) = self.media_lightbox.items.get_mut(slide_index) {
                    item.media_key = key;
                    item.original_fetcher = None;
                }
                if self.media_lightbox.status_message.as_deref() == Some("Loading original…") {
                    self.media_lightbox.status_message = None;
                }
            }
            Err(err) => {
                self.media_lightbox.status_message = Some(format!("Original load failed: {err}"));
            }
        }
        HostEffects::none()
    }

    pub(super) fn handle_media_lightbox_save_finished(
        &mut self,
        request_gen: u64,
        result: Result<PathBuf, String>,
    ) -> HostEffects {
        if request_gen != self.media_lightbox.save_gen || !self.media_lightbox.is_open {
            return HostEffects::none();
        }
        match result {
            Ok(saved) => {
                self.media_lightbox.status_message =
                    Some(format!("Saved to {}", saved.display()));
            }
            Err(err) => {
                self.media_lightbox.status_message = Some(format!("Save failed: {err}"));
            }
        }
        HostEffects::none()
    }

    fn spawn_lightbox_save_task(
        &mut self,
        item: &MediaLightboxItem,
        dest: LightboxSaveDest,
    ) -> HostEffects {
        // Resolve any in-memory ephemeral bytes cheaply on the GUI thread (Arc clone),
        // then offload all disk reads and atomic writes to `spawn_blocking` via `shell_tasks`.
        let primary_ephem = match &item.media_key {
            MediaKey::Ephemeral(_) => self.media.get_private_bytes(&item.media_key),
            MediaKey::Disk(_) => None,
        };
        let fallback_ephem = item.fallback_thumbnail.as_ref().and_then(|k| match k {
            MediaKey::Ephemeral(_) => self.media.get_private_bytes(k),
            MediaKey::Disk(_) => None,
        });
        let primary_disk = match &item.media_key {
            MediaKey::Disk(p) => Some(p.clone()),
            MediaKey::Ephemeral(_) => None,
        };
        let fallback_disk = item.fallback_thumbnail.as_ref().and_then(|k| match k {
            MediaKey::Disk(p) => Some(p.clone()),
            MediaKey::Ephemeral(_) => None,
        });

        self.media_lightbox.save_gen = self.media_lightbox.save_gen.wrapping_add(1);
        let request_gen = self.media_lightbox.save_gen;
        self.media_lightbox.status_message = Some("Saving…".to_string());

        let job = move || -> Result<PathBuf, String> {
            let bytes: Vec<u8> = if let Some(buf) = primary_ephem {
                buf.to_vec()
            } else if let Some(ref p) = primary_disk
                && let Ok(b) = std::fs::read(p)
            {
                b
            } else if let Some(buf) = fallback_ephem {
                buf.to_vec()
            } else if let Some(ref p) = fallback_disk
                && let Ok(b) = std::fs::read(p)
            {
                b
            } else {
                return Err("Media bytes are not loaded yet".to_string());
            };
            match dest {
                LightboxSaveDest::UniqueInDir { save_dir, filename } => {
                    write_saved_media_unique(&save_dir, &filename, &bytes)
                }
                LightboxSaveDest::ExplicitPath(path) => write_saved_media_to_path(&path, &bytes),
            }
        };

        let mut fx = HostEffects::none();
        fx.shell_tasks.push(Box::pin(async move {
            let result = match tokio::runtime::Handle::try_current() {
                Ok(handle) => match handle.spawn_blocking(job).await {
                    Ok(res) => res,
                    Err(e) => Err(format!("Media save task failed: {e}")),
                },
                Err(_) => job(),
            };
            crate::shell_core::ShellAction::MediaLightboxSaveFinished {
                request_gen,
                result,
            }
        }));
        fx
    }

    fn open_lightbox_video_external(&mut self, item: &MediaLightboxItem) -> bool {
        let is_sandboxed = self.settings.profile().is_sandboxed;
        match &item.media_key {
            MediaKey::Disk(path) if path.is_file() => {
                let path_str = path.to_string_lossy().into_owned();
                self.play_unified_feed_external_media(&path_str, true)
            }
            MediaKey::Ephemeral(_) => {
                if let Some(bytes) = self.media.get_private_bytes(&item.media_key) {
                    let ext = infer_media_extension(item);
                    let player = self.external_media_player();
                    if let Ok(staged) = crate::player::open_ephemeral_media_player_with(
                        &player,
                        &bytes,
                        Some(ext),
                        is_sandboxed,
                    ) {
                        self.recorded_external_media
                            .push(staged.to_string_lossy().into_owned());
                        return true;
                    }
                }
                if let Some(url) = item
                    .external_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|u| !u.is_empty())
                {
                    return self.play_unified_feed_external_media(url, false);
                }
                false
            }
            _ => {
                if let Some(url) = item
                    .external_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|u| !u.is_empty())
                {
                    return self.play_unified_feed_external_media(url, false);
                }
                false
            }
        }
    }
}
