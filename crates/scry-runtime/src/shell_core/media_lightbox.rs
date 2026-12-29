use std::path::Path;

use scry_core::{CardMediaTileKind, MediaKey};

pub use crate::shell_core::saved_media::MediaBytesFetcher as LightboxOriginalFetcher;
use crate::router::RuntimeRouter;
use crate::settings_controller::SettingsPluginHost;
use crate::shell_core::{HostEffects, RuntimeWindowId, SavedMediaExportRequest, ShellCore, resolve_target_window};

pub use scry_plugin_sdk::media_requests::{MediaLightboxItem, MediaLightboxRequest};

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

    /// Computes `(width, height)` in logical pixels for displaying an image with `natural_dims`
    /// inside `stage_size` under the current zoom mode.
    pub fn display_size(
        self,
        natural_dims: (u32, u32),
        stage_size: (f32, f32),
        allow_fit_upscale: bool,
    ) -> (f32, f32) {
        let nat_w = natural_dims.0.max(1) as f32;
        let nat_h = natural_dims.1.max(1) as f32;
        match self.scale_factor() {
            Some(scale) => ((nat_w * scale).max(1.0), (nat_h * scale).max(1.0)),
            None => {
                let avail_w = stage_size.0.max(1.0);
                let avail_h = stage_size.1.max(1.0);
                let mut scale = (avail_w / nat_w).min(avail_h / nat_h);
                if !allow_fit_upscale {
                    scale = scale.clamp(0.05, 1.0);
                }
                ((nat_w * scale).max(1.0), (nat_h * scale).max(1.0))
            }
        }
    }
}

/// Toolkit-agnostic rectangle for lightbox fit-to-viewport bounds calculation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightboxRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl LightboxRect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.width && py >= self.y && py <= self.y + self.height
    }
}

/// Computes the centered, aspect-fitted image rectangle inside `viewport` after subtracting
/// symmetric `(pad_x, pad_y)` padding.
pub fn fit_contained_rect(
    viewport: LightboxRect,
    pad_x: f32,
    pad_y: f32,
    natural_dims: (u32, u32),
) -> LightboxRect {
    let avail_w = (viewport.width - 2.0 * pad_x).max(1.0);
    let avail_h = (viewport.height - 2.0 * pad_y).max(1.0);
    let (draw_w, draw_h) = MediaLightboxZoom::Fit.display_size(natural_dims, (avail_w, avail_h), true);
    let x = viewport.x + pad_x + (avail_w - draw_w) * 0.5;
    let y = viewport.y + pad_y + (avail_h - draw_h) * 0.5;
    LightboxRect::new(x, y, draw_w, draw_h)
}

/// Semantic tone of a `MediaLightbox` status notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightboxStatusTone {
    Info,
    Success,
    Error,
}

/// Typed status notification displayed in the `MediaLightbox` bar across `scry-iced` and `scry-egui`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LightboxStatus {
    pub tone: LightboxStatusTone,
    pub text: String,
}

impl LightboxStatus {
    pub fn info(text: impl Into<String>) -> Self {
        Self {
            tone: LightboxStatusTone::Info,
            text: text.into(),
        }
    }

    pub fn success(text: impl Into<String>) -> Self {
        Self {
            tone: LightboxStatusTone::Success,
            text: text.into(),
        }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self {
            tone: LightboxStatusTone::Error,
            text: text.into(),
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
    ToggleFilmstrip,
}

/// Toolkit-free `ShellCore` state for the in-window full-viewport `MediaLightbox` overlay.
#[derive(Debug, Clone, Default)]
pub struct MediaLightboxState {
    pub is_open: bool,
    pub window_id: Option<RuntimeWindowId>,
    pub source_tab_id: Option<scry_core::TabId>,
    pub items: Vec<MediaLightboxItem>,
    pub index: usize,
    pub zoom: MediaLightboxZoom,
    pub filmstrip_open: bool,
    pub is_private: bool,
    pub status: Option<LightboxStatus>,
    pub is_loading_original: bool,
    pub open_gen: u64,
    pub load_gen: u64,
    pub save_gen: u64,
}

impl MediaLightboxState {
    pub fn current_item(&self) -> Option<&MediaLightboxItem> {
        self.items.get(self.index)
    }

    /// Returns `true` when the collapsible right-edge thumbnail filmstrip should be rendered
    /// (user has filmstrip enabled and the lightbox contains more than one slide).
    pub fn show_filmstrip(&self) -> bool {
        self.filmstrip_open && self.items.len() > 1
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn status_text(&self) -> Option<&str> {
        self.status
            .as_ref()
            .map(|s| s.text.as_str())
            .filter(|t| !t.trim().is_empty())
    }

    pub fn counter_label(&self) -> Option<String> {
        if self.items.is_empty() {
            return None;
        }
        let display_idx = self.index.saturating_add(1).min(self.items.len());
        Some(format!("{display_idx} / {}", self.items.len()))
    }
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
        self.media_lightbox.source_tab_id = self
            .workspace
            .window(wid)
            .and_then(|w| w.tab_tree().active_tab_id);
        self.media_lightbox.items = req.items;
        self.media_lightbox.index = initial_index;
        self.media_lightbox.zoom = MediaLightboxZoom::Fit;
        self.media_lightbox.filmstrip_open = self.settings.shell_settings().lightbox_filmstrip_open;
        self.media_lightbox.is_private = req.is_private;
        self.media_lightbox.status = None;
        self.media_lightbox.is_loading_original = false;
        self.media_lightbox.open_gen = self.media_lightbox.open_gen.wrapping_add(1);
        fx.merge(self.ensure_current_lightbox_original_loaded());
        fx.merge(self.sync_lightbox_source_focus());
        fx
    }

    /// Closes the `MediaLightbox` overlay and releases its lightweight metadata list and any
    /// transient `lightbox:` ephemeral payloads immediately.
    pub(super) fn close_media_lightbox_internal(&mut self) -> HostEffects {
        let fx = if self.media_lightbox.is_open {
            self.sync_lightbox_source_focus()
        } else {
            HostEffects::none()
        };
        if matches!(self.active_modal, crate::shell_core::ActiveModal::MediaLightbox(_)) {
            self.active_modal = crate::shell_core::ActiveModal::None;
        }
        for item in self.media_lightbox.items.drain(..) {
            if item
                .media_key
                .as_ephemeral_key()
                .is_some_and(|k| k.starts_with("lightbox:"))
            {
                self.media.remove_private_bytes(&item.media_key);
            }
        }
        self.media_lightbox.is_open = false;
        self.media_lightbox.window_id = None;
        self.media_lightbox.source_tab_id = None;
        self.media_lightbox.index = 0;
        self.media_lightbox.zoom = MediaLightboxZoom::Fit;
        self.media_lightbox.is_private = false;
        self.media_lightbox.status = None;
        self.media_lightbox.is_loading_original = false;
        self.media_lightbox.open_gen = self.media_lightbox.open_gen.wrapping_add(1);
        self.media_lightbox.load_gen = self.media_lightbox.load_gen.wrapping_add(1);
        self.media_lightbox.save_gen = self.media_lightbox.save_gen.wrapping_add(1);
        fx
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
                    let next_idx = (self.media_lightbox.index + 1) % len;
                    return self.select_lightbox_index(next_idx);
                }
                HostEffects::none()
            }
            MediaLightboxAction::Prev => {
                let len = self.media_lightbox.items.len();
                if len > 1 {
                    let prev_idx = (self.media_lightbox.index + len - 1) % len;
                    return self.select_lightbox_index(prev_idx);
                }
                HostEffects::none()
            }
            MediaLightboxAction::JumpTo(idx) => {
                if idx < self.media_lightbox.items.len() {
                    return self.select_lightbox_index(idx);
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
            MediaLightboxAction::SaveQuick | MediaLightboxAction::SaveAs => {
                let Some(item) = self.media_lightbox.current_item().cloned() else {
                    return HostEffects::none();
                };
                let save_as = matches!(action, MediaLightboxAction::SaveAs);
                let suggested_filename = if item.suggested_filename.trim().is_empty() {
                    format!("media.{}", infer_media_extension(&item))
                } else {
                    item.suggested_filename.clone()
                };
                let active_tab = self
                    .media_lightbox
                    .window_id
                    .and_then(|wid| self.workspace.window(wid))
                    .and_then(|w| w.tab_tree().active_tab_id);
                let media_key_is_thumbnail = item
                    .fallback_thumbnail
                    .as_ref()
                    .is_some_and(|thumb| thumb == &item.media_key);
                let (cached_key, fallback_key) =
                    if item.kind == CardMediaTileKind::Video && media_key_is_thumbnail {
                        // Never silently export a poster thumbnail as `.mp4`/`.webm`.
                        (None, None)
                    } else {
                        (Some(item.media_key), item.fallback_thumbnail)
                    };
                self.start_saved_media_export_internal(SavedMediaExportRequest {
                    tab_id: active_tab,
                    cached_key,
                    fallback_key,
                    disk_candidates: Vec::new(),
                    remote_fetcher: item.original_fetcher,
                    suggested_filename,
                    save_as,
                    from_lightbox: true,
                })
            }
            MediaLightboxAction::OpenExternalVideo => {
                if let Some(item) = self.media_lightbox.current_item().cloned() {
                    if self.open_lightbox_video_external(&item) {
                        self.media_lightbox.status =
                            Some(LightboxStatus::success("Opened in external media player"));
                    } else {
                        self.media_lightbox.status =
                            Some(LightboxStatus::error("No playable video source available"));
                    }
                }
                HostEffects::none()
            }
            MediaLightboxAction::ToggleFilmstrip => {
                if self.media_lightbox.items.len() > 1 {
                    let next = !self.media_lightbox.filmstrip_open;
                    self.media_lightbox.filmstrip_open = next;
                    let in_private_window = self
                        .media_lightbox
                        .window_id
                        .and_then(|wid| self.workspace.window(wid))
                        .is_some_and(|w| w.tab_tree().is_private_window);
                    if !self.media_lightbox.is_private && !in_private_window {
                        self.settings.set_lightbox_filmstrip_open(next);
                    }
                }
                HostEffects::none()
            }
        }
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
        self.media_lightbox.status = Some(LightboxStatus::info("Loading original…"));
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
            let is_transient_lightbox = key
                .as_ephemeral_key()
                .is_some_and(|k| k.starts_with("lightbox:"));
            let retain_bytes = !is_transient_lightbox
                || (self.media_lightbox.is_open
                    && self
                        .media_lightbox
                        .items
                        .iter()
                        .any(|item| &item.media_key == key));
            if retain_bytes {
                self.media.invalidate_key(key.clone());
                if let Some(bytes) = opt_bytes {
                    self.media.store_private_bytes(key, bytes.clone());
                }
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
                if self.media_lightbox.status_text() == Some("Loading original…") {
                    self.media_lightbox.status = None;
                }
            }
            Err(err) => {
                self.media_lightbox.status =
                    Some(LightboxStatus::error(format!("Original load failed: {err}")));
            }
        }
        HostEffects::none()
    }

    fn select_lightbox_index(&mut self, idx: usize) -> HostEffects {
        self.media_lightbox.index = idx;
        self.media_lightbox.zoom = MediaLightboxZoom::Fit;
        self.media_lightbox.status = None;
        let mut fx = self.ensure_current_lightbox_original_loaded();
        fx.merge(self.sync_lightbox_source_focus());
        fx
    }

    /// Synchronizes the originating tab's focused post/card and scroll position to the currently
    /// viewed `MediaLightbox` slide so exiting the lightbox lands directly on that post.
    fn sync_lightbox_source_focus(&mut self) -> HostEffects {
        let Some(item_key) = self
            .media_lightbox
            .current_item()
            .and_then(|it| it.source_item_key)
        else {
            return HostEffects::none();
        };
        let Some(wid) = self.media_lightbox.window_id else {
            return HostEffects::none();
        };
        let Some((tab_id, kind_snap)) = self.workspace.window(wid).and_then(|w| {
            let tid = self
                .media_lightbox
                .source_tab_id
                .or(w.tab_tree().active_tab_id)?;
            let node = w.tab_tree().nodes.get(&tid)?;
            Some((tid, node.kind.clone()))
        }) else {
            return HostEffects::none();
        };

        match kind_snap {
            scry_core::ShellTabKind::View(route) => {
                let outcome = self.router.as_mut().focus_item_in_tab(
                    &self.workspace,
                    tab_id,
                    &route,
                    item_key,
                    &mut self.media,
                );
                self.apply_plugin_outcome(Some(&route.plugin_id), outcome)
            }
            scry_core::ShellTabKind::Container => {
                let resolved_mode = self
                    .workspace
                    .window(wid)
                    .and_then(|w| self.resolved_container_view_mode(w.tab_tree(), tab_id));
                match resolved_mode {
                    Some(scry_core::ContainerViewMode::PluginMerged) => {
                        let merge_pid = self
                            .workspace
                            .window(wid)
                            .and_then(|w| self.homogeneous_container_plugin(w.tab_tree(), tab_id))
                            .map(|(pid, _)| pid);
                        if let Some(pid) = merge_pid {
                            let outcome = self.router.as_mut().focus_item_in_plugin_tab(
                                &self.workspace,
                                tab_id,
                                pid,
                                item_key,
                                &mut self.media,
                            );
                            return self.apply_plugin_outcome(Some(pid), outcome);
                        }
                        HostEffects::none()
                    }
                    Some(scry_core::ContainerViewMode::UnifiedFeed) => {
                        self.focus_unified_feed_item_in_container(wid, tab_id, item_key)
                    }
                    _ => HostEffects::none(),
                }
            }
            scry_core::ShellTabKind::Blank => HostEffects::none(),
        }
    }

    fn open_lightbox_video_external(&mut self, item: &MediaLightboxItem) -> bool {
        let is_sandboxed = self.settings.profile().is_sandboxed;
        // Plugins populate `media_key` with `fallback_thumbnail` when the full video is not yet
        // downloaded locally so the lightbox can render a poster frame. Never hand that thumbnail
        // image to the external player; fall through to `external_url` to stream the actual video.
        let media_key_is_thumbnail = item
            .fallback_thumbnail
            .as_ref()
            .is_some_and(|thumb| thumb == &item.media_key);
        if !media_key_is_thumbnail {
            match &item.media_key {
                MediaKey::Disk(path) if path.is_file() => {
                    let path_str = path.to_string_lossy().into_owned();
                    return self.play_unified_feed_external_media(&path_str, true);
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
                }
                _ => {}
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_contained_rect_centers_aspect_ratio_inside_padded_viewport() {
        let vp = LightboxRect::new(0.0, 0.0, 1048.0, 632.0);
        // Subtracting 24px X and 16px Y leaves 1000x600.
        // A 2000x600 wide image fits to 1000x300 centered vertically (y = 16 + 150 = 166).
        let fitted = fit_contained_rect(vp, 24.0, 16.0, (2000, 600));
        assert!((fitted.x - 24.0).abs() < 0.01);
        assert!((fitted.y - 166.0).abs() < 0.01);
        assert!((fitted.width - 1000.0).abs() < 0.01);
        assert!((fitted.height - 300.0).abs() < 0.01);
        assert!(fitted.contains(500.0, 300.0));
        assert!(!fitted.contains(500.0, 20.0));
    }

    #[test]
    fn zoom_display_size_respects_upscale_clamp_and_custom_scale() {
        let (w, h) = MediaLightboxZoom::Fit.display_size((200, 100), (1000.0, 800.0), false);
        assert_eq!((w, h), (200.0, 100.0));
        let (w_up, h_up) = MediaLightboxZoom::Fit.display_size((200, 100), (1000.0, 800.0), true);
        assert_eq!((w_up, h_up), (1000.0, 500.0));
        let (w_zoom, h_zoom) =
            MediaLightboxZoom::Custom(150).display_size((200, 100), (1000.0, 800.0), false);
        assert_eq!((w_zoom, h_zoom), (300.0, 150.0));
    }

    #[test]
    fn lightbox_status_and_presentation_helpers() {
        let mut state = MediaLightboxState::default();
        assert_eq!(state.counter_label(), None);
        assert_eq!(state.status_text(), None);

        state.status = Some(LightboxStatus::error("Save failed: disk full"));
        assert_eq!(state.status_text(), Some("Save failed: disk full"));
        assert_eq!(state.status.as_ref().map(|s| s.tone), Some(LightboxStatusTone::Error));

        let item = MediaLightboxItem {
            media_key: MediaKey::Ephemeral("ephem://primary".into()),
            fallback_thumbnail: Some(MediaKey::Ephemeral("ephem://thumb".into())),
            kind: CardMediaTileKind::Video,
            title: "   ".to_string(),
            subtitle: String::new(),
            suggested_filename: "clip.mp4".to_string(),
            external_url: None,
            natural_dims: Some((640, 360)),
            original_fetcher: None,
            source_item_key: None,
        };
        assert_eq!(item.display_title(), "clip.mp4");
        assert_eq!(item.video_display_title(), "clip.mp4");

        let media = crate::MediaStore::new();
        assert!(item.resolve_display_key(&media).is_none());
        media.store_private_bytes(
            item.fallback_thumbnail.as_ref().unwrap(),
            vec![1, 2, 3],
        );
        assert_eq!(
            item.resolve_display_key(&media),
            item.fallback_thumbnail.as_ref()
        );
        media.store_private_bytes(&item.media_key, vec![4, 5, 6]);
        assert_eq!(item.resolve_display_key(&media), Some(&item.media_key));
    }
}
