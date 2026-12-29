//! Declarative media lightbox and `SavedMedia` export request DTOs emitted by plugins.

use std::path::PathBuf;
use std::sync::Arc;

use scry_core::{CardMediaTileKind, MediaKey, TabId};

type MediaBytesFetchFuture =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<u8>, String>> + Send + 'static>>;
type MediaBytesFetchFn = dyn Fn() -> MediaBytesFetchFuture + Send + Sync;

/// Boxed async fetcher supplied by a plugin to download and verify full-resolution original
/// media bytes on demand (reusing the plugin's own `CookieStore`, `User-Agent`, and
/// `EndpointRateLimiter`) for both `MediaLightbox` and `SavedMedia` exports.
#[derive(Clone)]
pub struct MediaBytesFetcher(Arc<MediaBytesFetchFn>);

impl MediaBytesFetcher {
    pub fn new<F, Fut>(f: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Result<Vec<u8>, String>> + Send + 'static,
    {
        Self(Arc::new(move || Box::pin(f())))
    }

    pub fn fetch(&self) -> MediaBytesFetchFuture {
        (self.0)()
    }
}

impl std::fmt::Debug for MediaBytesFetcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MediaBytesFetcher(..)")
    }
}

impl PartialEq for MediaBytesFetcher {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for MediaBytesFetcher {}

/// Declarative `SavedMedia` export request emitted by any `PluginCore` (`PluginOutcome::with_saved_media_export`)
/// or `MediaLightbox` into [`ShellCore`].
#[derive(Debug, Clone)]
pub struct SavedMediaExportRequest {
    pub tab_id: Option<TabId>,
    pub cached_key: Option<MediaKey>,
    pub fallback_key: Option<MediaKey>,
    pub disk_candidates: Vec<PathBuf>,
    pub remote_fetcher: Option<MediaBytesFetcher>,
    pub suggested_filename: String,
    pub save_as: bool,
    pub from_lightbox: bool,
}


pub use MediaBytesFetcher as LightboxOriginalFetcher;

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
    /// Optional stream item key of the originating post/card in the active tab so navigating
    /// slides inside `MediaLightbox` keeps the underlying tab's focused item synchronized.
    pub source_item_key: Option<u64>,
}

impl MediaLightboxItem {
    /// Non-empty display title for the top bar, falling back to `suggested_filename`.
    pub fn display_title(&self) -> &str {
        if !self.title.trim().is_empty() {
            self.title.as_str()
        } else {
            self.suggested_filename.as_str()
        }
    }

    /// Display title for video stage cards, falling back to `"Video attachment"`.
    pub fn video_display_title(&self) -> &str {
        if !self.title.trim().is_empty() {
            self.title.as_str()
        } else if !self.suggested_filename.trim().is_empty() {
            self.suggested_filename.as_str()
        } else {
            "Video attachment"
        }
    }

    /// Returns whether `key` is already locally readable on disk or in `media`'s private RAM store.
    pub fn is_key_ready(key: &MediaKey, media: &crate::MediaStore) -> bool {
        match key {
            MediaKey::Disk(p) => p.is_file(),
            MediaKey::Ephemeral(_) => media.has_private_bytes(key),
        }
    }

    /// Resolves the highest-fidelity locally ready key (primary `media_key`, else `fallback_thumbnail`).
    pub fn resolve_display_key<'a>(&'a self, media: &crate::MediaStore) -> Option<&'a MediaKey> {
        if Self::is_key_ready(&self.media_key, media) {
            Some(&self.media_key)
        } else {
            self.fallback_thumbnail
                .as_ref()
                .filter(|k| Self::is_key_ready(k, media))
        }
    }

    /// Resolves natural pixel dimensions from `media` (primary key), `natural_dims`, or fallback thumbnail.
    pub fn resolve_natural_dims(&self, media: &crate::MediaStore) -> Option<(u32, u32)> {
        media
            .resolve_full_dimensions(self.media_key.clone())
            .or(self.natural_dims)
            .or_else(|| {
                self.fallback_thumbnail
                    .as_ref()
                    .and_then(|k| media.resolve_full_dimensions(k.clone()))
            })
    }
}

/// Request emitted by any plugin (`PluginOutcome::with_open_lightbox`) or `UnifiedFeed` to open
/// the shared in-window [`MediaLightboxState`] overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaLightboxRequest {
    pub items: Vec<MediaLightboxItem>,
    pub initial_index: usize,
    pub is_private: bool,
}

