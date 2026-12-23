//! Local `file://` and RAM-only `private://` image/GIF/WebP loaders, trilinear mipmap helpers,
//! per-`PrivateTab` texture eviction, and interactive [`CardMedia`] (`Thumbnail ↔ Fit ↔ 1:1`).

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, RwLock};

use scry_core::{
    CardMediaSpec, ImageScalingMode, MediaExpansionMode, MediaKey, TabId, clamp_stream_item_key,
};
use scry_runtime::{MediaStore, SharedPrivateBytes};
use egui::{Align, Color32, CornerRadius, Id, Image, Rect, Sense, Stroke, Ui, Vec2};

pub use scry_core::{
    HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE, MIN_SIDE_BY_SIDE_TEXT_WIDTH,
    compute_fitted_expanded_image_dims, compute_thumbnail_pixel_dims, is_expanded_image_oversized,
    min_side_by_side_text_width, should_push_down_expanded_media,
};
pub use scry_runtime::{ExternalMediaPlayer, open_native_media_player};

use crate::expanded_media::{
    ExpandedMediaKind, ExpandedMediaParams, MediaClickOutcome, classify_media_click,
    show_expanded_media,
};
use crate::theme::AppPalette;

/// Shared registry mapping each live `PrivateTab` [`TabId`] to the ephemeral [`MediaKey`]s it has
/// loaded or rendered, enabling deterministic `ctx.forget_image` eviction when an individual
/// `PrivateTab` closes even while other private tabs remain open.
pub type SharedTabPrivateMedia = Arc<RwLock<HashMap<TabId, HashSet<MediaKey>>>>;

fn active_private_tab_id_slot() -> Id {
    Id::unique("scry_egui_active_private_tab_id")
}

fn shared_tab_private_media_slot() -> Id {
    Id::unique("scry_egui_shared_tab_private_media")
}

/// Sets (or clears) the `PrivateTab` [`TabId`] currently rendering into `ctx` so image loads
/// automatically associate `private://` URIs with that tab.
pub fn set_active_private_rendering_tab(ctx: &egui::Context, tab_id: Option<TabId>) {
    let slot = active_private_tab_id_slot();
    ctx.data_mut(|d| {
        if let Some(tid) = tab_id {
            d.insert_temp(slot, tid);
        } else {
            d.remove_temp::<TabId>(slot);
        }
    });
}

/// Reads the `PrivateTab` [`TabId`] currently rendering into `ctx`, if any.
pub fn active_private_rendering_tab(ctx: &egui::Context) -> Option<TabId> {
    let slot = active_private_tab_id_slot();
    ctx.data(|d| d.get_temp::<TabId>(slot))
}

/// Records that `tab_id` has referenced ephemeral `key` on `ctx`.
pub fn record_tab_private_media(ctx: &egui::Context, tab_id: TabId, key: &MediaKey) {
    if !key.is_ephemeral() {
        return;
    }
    let map_slot = shared_tab_private_media_slot();
    let maybe_map = ctx.data(|d| d.get_temp::<SharedTabPrivateMedia>(map_slot));
    if let Some(map_arc) = maybe_map
        && let Ok(mut guard) = map_arc.write()
    {
        guard.entry(tab_id).or_default().insert(key.clone());
    }
}

/// Custom [`egui::load::BytesLoader`] serving `private://` URIs zero-copy from RAM-backed
/// [`SharedPrivateBytes`] so `PrivateTab` and unpinned media never touch disk, direct HTTP, or a
/// duplicate loader slice cache.
pub struct PrivateMediaBytesLoader {
    private_bytes: SharedPrivateBytes,
    tab_media: SharedTabPrivateMedia,
}

impl PrivateMediaBytesLoader {
    pub fn new(private_bytes: SharedPrivateBytes) -> Self {
        Self::with_tab_registry(private_bytes, Arc::new(RwLock::new(HashMap::new())))
    }

    pub fn with_tab_registry(
        private_bytes: SharedPrivateBytes,
        tab_media: SharedTabPrivateMedia,
    ) -> Self {
        Self {
            private_bytes,
            tab_media,
        }
    }
}

impl egui::load::BytesLoader for PrivateMediaBytesLoader {
    fn id(&self) -> &str {
        egui::generate_loader_id!(PrivateMediaBytesLoader)
    }

    fn load(&self, ctx: &egui::Context, uri: &str) -> egui::load::BytesLoadResult {
        let Some(ephem_key) = uri.strip_prefix("private://") else {
            return Err(egui::load::LoadError::NotSupported);
        };
        if let Some(tid) = active_private_rendering_tab(ctx)
            && let Ok(mut guard) = self.tab_media.write()
        {
            guard
                .entry(tid)
                .or_default()
                .insert(MediaKey::ephemeral(ephem_key));
        }
        let raw_arc = self
            .private_bytes
            .read()
            .ok()
            .and_then(|g| g.get(ephem_key).cloned())
            .ok_or_else(|| egui::load::LoadError::Loading("private media missing".to_string()))?;
        let mime = scry_runtime::sniff_media_format(&raw_arc).and_then(|fmt| match fmt {
            scry_runtime::SniffedMediaFormat::Gif => Some("image/gif".to_string()),
            scry_runtime::SniffedMediaFormat::Webp => Some("image/webp".to_string()),
            scry_runtime::SniffedMediaFormat::Png => Some("image/png".to_string()),
            scry_runtime::SniffedMediaFormat::Jpeg => Some("image/jpeg".to_string()),
            scry_runtime::SniffedMediaFormat::Bmp => Some("image/bmp".to_string()),
            scry_runtime::SniffedMediaFormat::Svg => Some("image/svg+xml".to_string()),
            _ => None,
        });
        Ok(egui::load::BytesPoll::Ready {
            size: None,
            bytes: egui::load::Bytes::Shared(raw_arc),
            mime,
        })
    }

    fn forget(&self, _uri: &str) {}

    fn forget_all(&self) {}

    fn byte_size(&self) -> usize {
        0
    }
}

/// Converts a domain [`MediaKey`] into a local `file://` or RAM-only `private://` `egui` image URI.
pub fn media_key_to_uri(key: &MediaKey) -> String {
    match key {
        MediaKey::Disk(path) => {
            #[cfg(windows)]
            {
                let normalized = path.to_string_lossy().replace('\\', "/");
                if normalized.starts_with('/') {
                    format!("file://{normalized}")
                } else {
                    format!("file:///{normalized}")
                }
            }
            #[cfg(not(windows))]
            {
                format!("file://{}", path.to_string_lossy())
            }
        }
        MediaKey::Ephemeral(ephem) => format!("private://{ephem}"),
    }
}

/// Extracts the local filesystem path string from a `file://` URI produced by [`media_key_to_uri`].
#[cfg(feature = "wgpu")]
pub(crate) fn file_uri_to_path_str(uri: &str) -> Option<&str> {
    let raw = uri.strip_prefix("file://")?;
    #[cfg(windows)]
    {
        if let Some(stripped) = raw.strip_prefix('/') {
            return Some(stripped);
        }
    }
    Some(raw)
}

/// Hardware trilinear mipmapped [`egui::TextureOptions`] for sharp downscaled images.
pub fn trilinear_mipmap_texture_options() -> egui::TextureOptions {
    egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))
}

/// Installs `egui_extras` local image/GIF/WebP loaders (with zero HTTP support) plus
/// [`PrivateMediaBytesLoader`] once per [`egui::Context`].
pub fn install_scry_image_loaders(ctx: &egui::Context, private_bytes: SharedPrivateBytes) {
    let default_reg: SharedTabPrivateMedia = Arc::new(RwLock::new(HashMap::new()));
    install_scry_image_loaders_with_registry(ctx, private_bytes, default_reg);
}

/// Installs crisp UI fonts, `egui_extras` local loaders, and [`PrivateMediaBytesLoader`] wired to `tab_media`.
pub fn install_scry_image_loaders_with_registry(
    ctx: &egui::Context,
    private_bytes: SharedPrivateBytes,
    tab_media: SharedTabPrivateMedia,
) {
    crate::fonts::install_scry_fonts(ctx);
    let flag_id = Id::unique("scry_egui_loaders_installed");
    let map_slot = shared_tab_private_media_slot();
    let already = ctx.data_mut(|d| {
        d.insert_temp(map_slot, Arc::clone(&tab_media));
        let v = d.get_temp::<bool>(flag_id).unwrap_or(false);
        if !v {
            d.insert_temp(flag_id, true);
        }
        v
    });
    if !already {
        egui_extras::install_image_loaders(ctx);
        ctx.add_bytes_loader(Arc::new(PrivateMediaBytesLoader::with_tab_registry(
            private_bytes,
            tab_media,
        )));
    }
}

type StreamingGifTextureMap = Arc<std::sync::Mutex<HashMap<MediaKey, (u64, egui::TextureHandle)>>>;

fn streaming_gif_texture_slot() -> Id {
    Id::unique("scry_egui_streaming_gif_textures")
}

fn streaming_gif_textures_for(ctx: &egui::Context) -> StreamingGifTextureMap {
    let slot = streaming_gif_texture_slot();
    ctx.data_mut(|d| {
        Arc::clone(d.get_temp_mut_or_insert_with(slot, || {
            Arc::new(std::sync::Mutex::new(HashMap::new()))
        }))
    })
}

const MAX_EGUI_TILED_CPU_TEXTURES: usize = 64;

struct EguiTiledCpuTile {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    handle: egui::TextureHandle,
}

struct EguiTiledCpuEntry {
    epoch: scry_runtime::MediaCacheEpoch,
    physical_width: u32,
    physical_height: u32,
    tiles: Vec<EguiTiledCpuTile>,
    last_used: u64,
}

#[derive(Default)]
struct EguiTiledCpuTextureCache {
    tick: u64,
    entries: HashMap<(MediaKey, u32, u32), EguiTiledCpuEntry>,
}

type SharedTiledCpuTextureCache = Arc<std::sync::Mutex<EguiTiledCpuTextureCache>>;

fn tiled_cpu_texture_slot() -> Id {
    Id::unique("scry_egui_tiled_cpu_textures")
}

fn tiled_cpu_textures_for(ctx: &egui::Context) -> SharedTiledCpuTextureCache {
    let slot = tiled_cpu_texture_slot();
    ctx.data_mut(|d| {
        Arc::clone(d.get_temp_mut_or_insert_with(slot, || {
            Arc::new(std::sync::Mutex::new(EguiTiledCpuTextureCache::default()))
        }))
    })
}

/// Evicts all `file://`, `private://`, streamed GIF, and `TiledCpu` textures for `purged_keys`
/// from `ctx`.
pub fn forget_private_media_keys(ctx: &egui::Context, purged_keys: &HashSet<MediaKey>) {
    if purged_keys.is_empty() {
        return;
    }
    let gif_map = streaming_gif_textures_for(ctx);
    if let Ok(mut guard) = gif_map.lock() {
        for key in purged_keys {
            guard.remove(key);
        }
    }
    let tiled_map = tiled_cpu_textures_for(ctx);
    if let Ok(mut guard) = tiled_map.lock() {
        guard.entries.retain(|(k, _, _), _| !purged_keys.contains(k));
    }
    for key in purged_keys {
        let uri = media_key_to_uri(key);
        ctx.forget_image(&uri);
    }
}

/// Kind of attachment rendered inside [`CardMedia`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CardMediaKind {
    #[default]
    StaticImage,
    AnimatedGif,
    Video {
        badge_label: String,
    },
}

/// Immediate-mode layout and interaction result returned by [`CardMedia::show`].
#[derive(Debug, Clone, Copy)]
pub struct CardMediaResponse {
    pub rect: Rect,
    pub zoom_button_rect: Option<Rect>,
    pub hscroll_active: bool,
    pub scroll_x: f32,
    pub toggle_expand_clicked: bool,
    pub toggle_zoom_clicked: bool,
    pub secondary_clicked: bool,
}

impl Default for CardMediaResponse {
    fn default() -> Self {
        Self {
            rect: Rect::NOTHING,
            zoom_button_rect: None,
            hscroll_active: false,
            scroll_x: 0.0,
            toggle_expand_clicked: false,
            toggle_zoom_clicked: false,
            secondary_clicked: false,
        }
    }
}

pub(crate) fn media_hscroll_offset_slot(id_hash: u64) -> Id {
    Id::unique(("scry_egui_media_hscroll_x", id_hash))
}

/// Reads the most recently clamped horizontal scroll offset (`px`) of the `1:1` full-resolution
/// media horizontal scroller identified by `id_hash`.
pub fn media_hscroll_offset_by_id_hash(ctx: &egui::Context, id_hash: u64) -> f32 {
    ctx.data(|d| d.get_temp::<f32>(media_hscroll_offset_slot(id_hash)).unwrap_or(0.0))
}

/// Reads the most recently clamped horizontal scroll offset (`px`) of the `1:1` full-resolution
/// [`CardMedia`] constructed with `CardMedia::new(id_salt)`.
pub fn media_hscroll_offset(ctx: &egui::Context, id_salt: impl Hash) -> f32 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    id_salt.hash(&mut h);
    media_hscroll_offset_by_id_hash(ctx, h.finish())
}

/// Interactive media widget builder for [`crate::universal_card::UniversalCard`], rendering
/// hardware-mipmapped local `file://` and RAM-only `private://` images/GIFs/WebPs across
/// `Thumbnail ↔ Fit ↔ FullResolution` (`1:1`) zoom modes with media-scoped horizontal scrolling.
#[derive(Debug, Clone)]
pub struct CardMedia {
    id_hash: u64,
    tab_id: Option<TabId>,
    thumbnail_key: Option<MediaKey>,
    full_key: Option<MediaKey>,
    thumbnail_dims: Option<(u32, u32)>,
    natural_dims: Option<(u32, u32)>,
    kind: CardMediaKind,
    corner_badge: Option<String>,
    expansion_mode: MediaExpansionMode,
    max_thumbnail_box: f32,
    max_inner_width: f32,
    max_expanded_height: f32,
    col_gap: f32,
    font_scale: f32,
    extra_min_text_width: f32,
    image_scaling_mode: ImageScalingMode,
    for_screenshot: bool,
}

/// Alias of [`CardMedia`] for explicit toolkit naming.
pub type EguiCardMedia = CardMedia;

impl CardMedia {
    pub fn new(id_salt: impl Hash) -> Self {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        id_salt.hash(&mut h);
        Self {
            id_hash: h.finish(),
            tab_id: None,
            thumbnail_key: None,
            full_key: None,
            thumbnail_dims: None,
            natural_dims: None,
            kind: CardMediaKind::StaticImage,
            corner_badge: None,
            expansion_mode: MediaExpansionMode::Thumbnail,
            max_thumbnail_box: 125.0,
            max_inner_width: 700.0,
            max_expanded_height: 560.0,
            col_gap: 12.0,
            font_scale: 1.0,
            extra_min_text_width: 0.0,
            image_scaling_mode: ImageScalingMode::default(),
            for_screenshot: false,
        }
    }

    pub fn for_item(item_key: u64) -> Self {
        Self::new(("vs_egui_media", clamp_stream_item_key(item_key)))
    }

    pub fn for_item_attachment(item_key: u64, attachment_idx: usize) -> Self {
        if attachment_idx == 0 {
            Self::for_item(item_key)
        } else {
            Self::new((
                "vs_egui_media_att",
                clamp_stream_item_key(item_key),
                attachment_idx,
            ))
        }
    }

    pub fn tab_id(mut self, tab_id: Option<TabId>) -> Self {
        self.tab_id = tab_id;
        self
    }

    pub fn thumbnail(mut self, key: impl Into<MediaKey>) -> Self {
        self.thumbnail_key = Some(key.into());
        self
    }

    pub fn thumbnail_maybe(mut self, key: Option<MediaKey>) -> Self {
        self.thumbnail_key = key;
        self
    }

    pub fn full_media(mut self, key: impl Into<MediaKey>) -> Self {
        self.full_key = Some(key.into());
        self
    }

    pub fn full_media_maybe(mut self, key: Option<MediaKey>) -> Self {
        self.full_key = key;
        self
    }

    pub fn thumbnail_dims(mut self, dims: Option<(u32, u32)>) -> Self {
        self.thumbnail_dims = dims.filter(|&(w, h)| w > 0 && h > 0);
        self
    }

    pub fn natural_dims(mut self, dims: Option<(u32, u32)>) -> Self {
        self.natural_dims = dims.filter(|&(w, h)| w > 0 && h > 0);
        self
    }

    pub fn kind(mut self, kind: CardMediaKind) -> Self {
        self.kind = kind;
        self
    }

    /// Optional bottom-left corner overlay pill for collapsed image/GIF thumbnails (e.g. `"🔊"`
    /// for Soundpost attachments).
    pub fn corner_badge(mut self, badge: Option<String>) -> Self {
        self.corner_badge = badge.filter(|s| !s.trim().is_empty());
        self
    }

    pub fn expansion_mode(mut self, mode: MediaExpansionMode) -> Self {
        self.expansion_mode = mode;
        self
    }

    pub fn max_thumbnail_box(mut self, max_box: f32) -> Self {
        self.max_thumbnail_box = max_box.max(35.0);
        self
    }

    pub fn layout_bounds(mut self, max_inner_width: f32, max_expanded_height: f32) -> Self {
        self.max_inner_width = max_inner_width.max(120.0);
        self.max_expanded_height = max_expanded_height.max(120.0);
        self
    }

    pub fn col_gap(mut self, col_gap: f32) -> Self {
        self.col_gap = col_gap.max(0.0);
        self
    }

    pub fn font_scale(mut self, font_scale: f32) -> Self {
        self.font_scale = font_scale.clamp(0.5, 3.0);
        self
    }

    pub fn extra_min_text_width(mut self, extra: f32) -> Self {
        self.extra_min_text_width = extra.max(0.0);
        self
    }

    pub fn image_scaling_mode(mut self, mode: ImageScalingMode) -> Self {
        self.image_scaling_mode = mode;
        self
    }

    pub fn for_screenshot(mut self, for_screenshot: bool) -> Self {
        self.for_screenshot = for_screenshot;
        self
    }

    /// Resolves natural `(width, height)` from explicit metadata or `MediaStore` header probing.
    pub fn resolve_natural_dims(&self, store: &MediaStore) -> Option<(u32, u32)> {
        if let Some(dims) = self.natural_dims {
            return Some(dims);
        }
        if let Some(ref fk) = self.full_key
            && let Some(dims) = store.resolve_full_dimensions(fk.clone())
        {
            return Some(dims);
        }
        if let Some(ref tk) = self.thumbnail_key
            && let Some(dims) = store.resolve_full_dimensions(tk.clone())
        {
            return Some(dims);
        }
        self.thumbnail_dims
    }

    fn is_static_full_ready(&self, store: &MediaStore) -> bool {
        matches!(self.kind, CardMediaKind::StaticImage)
            && self
                .full_key
                .as_ref()
                .is_some_and(|fk| store.is_media_available(fk.clone()))
    }

    /// Computes the declarative [`CardMediaSpec`] matching [`Self::show`] so [`scry_core::UniversalCardSpec`]
    /// natural `Tight` width and height estimates stay synchronized.
    pub fn resolve_spec(&self, store: &MediaStore) -> CardMediaSpec {
        let (tn_w, tn_h) = match self.thumbnail_dims {
            Some((w, h)) => (Some(w), Some(h)),
            None => (None, None),
        };
        let resolved_nat = self.resolve_natural_dims(store);
        let (orig_w, orig_h) = match resolved_nat {
            Some((w, h)) => (Some(w), Some(h)),
            None => (None, None),
        };

        if matches!(self.kind, CardMediaKind::Video { .. }) {
            CardMediaSpec::Thumbnail {
                tn_w,
                tn_h,
                orig_w,
                orig_h,
                max_box: self.max_thumbnail_box,
                extra_height: 0.0,
            }
        } else if self.is_static_full_ready(store) && self.expansion_mode.is_full_resolution() {
            let (ow, oh) = resolved_nat.unwrap_or((125, 125));
            CardMediaSpec::FullResImage {
                orig_w: ow,
                orig_h: oh,
                scrollbar_allowance: HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE,
            }
        } else if self.expansion_mode.is_expanded() {
            let (ow, oh) = resolved_nat.unwrap_or((125, 125));
            CardMediaSpec::ExpandedImage {
                orig_w: ow,
                orig_h: oh,
                max_expanded_height: self.max_expanded_height,
            }
        } else {
            CardMediaSpec::Thumbnail {
                tn_w,
                tn_h,
                orig_w,
                orig_h,
                max_box: self.max_thumbnail_box,
                extra_height: 0.0,
            }
        }
    }

    /// Returns `true` when this media slot should stack vertically above the card's text column
    /// rather than side-by-side on the left.
    pub fn should_push_down(&self, store: &MediaStore) -> bool {
        let is_video = matches!(self.kind, CardMediaKind::Video { .. });
        if is_video || !self.expansion_mode.is_expanded() {
            return false;
        }
        let (ow, oh) = self.resolve_natural_dims(store).unwrap_or((125, 125));
        let avail_w = self.max_inner_width.max(120.0);
        if self.is_static_full_ready(store) && self.expansion_mode.is_full_resolution() {
            if (ow as f32) > avail_w + 0.5 {
                true
            } else {
                should_push_down_expanded_media(
                    self.max_inner_width,
                    ow as f32,
                    self.col_gap,
                    self.font_scale,
                    self.extra_min_text_width,
                )
            }
        } else {
            let (ew, _) = compute_fitted_expanded_image_dims(
                ow,
                oh,
                self.max_inner_width,
                self.max_expanded_height,
            );
            should_push_down_expanded_media(
                self.max_inner_width,
                ew,
                self.col_gap,
                self.font_scale,
                self.extra_min_text_width,
            )
        }
    }

    /// Renders the media widget in `ui` and returns [`CardMediaResponse`].
    pub fn show(self, ui: &mut Ui, store: &MediaStore, palette: &AppPalette) -> CardMediaResponse {
        let p = *palette;
        let effective_tid = self.tab_id.or_else(|| active_private_rendering_tab(ui.ctx()));
        if let Some(tid) = effective_tid {
            if let Some(ref tk) = self.thumbnail_key {
                record_tab_private_media(ui.ctx(), tid, tk);
            }
            if let Some(ref fk) = self.full_key {
                record_tab_private_media(ui.ctx(), tid, fk);
            }
        }

        let resolved_dims = self.resolve_natural_dims(store);
        let (tn_w, tn_h) = match self.thumbnail_dims {
            Some((w, h)) => (Some(w), Some(h)),
            None => (None, None),
        };
        let (orig_w, orig_h) = match resolved_dims {
            Some((w, h)) => (Some(w), Some(h)),
            None => (None, None),
        };
        let (thumb_px_w, thumb_px_h) =
            compute_thumbnail_pixel_dims(tn_w, tn_h, orig_w, orig_h, self.max_thumbnail_box);

        let tex_opts = trilinear_mipmap_texture_options();
        let avail_w = self.max_inner_width.max(120.0);
        let avail_h = self.max_expanded_height.max(120.0);
        let (ow, oh) = resolved_dims.unwrap_or((125, 125));
        let is_expanded = self.expansion_mode.is_expanded();
        let shift_held = ui.input(|i| i.modifiers.shift);

        let media_hit_id = Id::unique(("scry_egui_card_media_hit", self.id_hash));
        let mut out = CardMediaResponse::default();

        match &self.kind {
            CardMediaKind::Video { badge_label } => {
                let thumb_resp = if let Some(ref tk) = self.thumbnail_key
                    && store.is_media_available(tk.clone())
                {
                    let uri = media_key_to_uri(tk);
                    render_exact_media_image(
                        ui,
                        media_hit_id,
                        &uri,
                        Vec2::new(thumb_px_w, thumb_px_h),
                        CornerRadius::same(4),
                        tex_opts,
                        &p,
                    )
                } else {
                    render_media_placeholder(
                        ui,
                        media_hit_id,
                        thumb_px_w,
                        thumb_px_h,
                        "▶ Video",
                        &p,
                    )
                };
                handle_media_click_response(ui.ctx(), &thumb_resp, false, false, &mut out);

                let lbl = if badge_label.is_empty() {
                    "▶ VIDEO"
                } else {
                    badge_label.as_str()
                };
                let tile_rect = thumb_resp.rect;
                let galley = ui.fonts_mut(|f| {
                    f.layout_no_wrap(
                        lbl.to_string(),
                        egui::FontId::proportional(10.0),
                        p.text_primary,
                    )
                });
                let pad = Vec2::new(6.0, 2.5);
                let pill_sz = (galley.size() + pad * 2.0).ceil();
                let pill_min = egui::Pos2::new(
                    tile_rect.min.x + 6.0,
                    (tile_rect.max.y - pill_sz.y - 6.0).max(tile_rect.min.y + 2.0),
                );
                let pill_rect = Rect::from_min_size(pill_min, pill_sz);
                let [r, g, b, _] = p.bg_surface.to_srgba_unmultiplied();
                let pill_bg = Color32::from_rgba_unmultiplied(r, g, b, 224);
                let painter = ui.painter().with_clip_rect(tile_rect);
                painter.rect(
                    pill_rect,
                    CornerRadius::same(4),
                    pill_bg,
                    Stroke::new(1.0, p.accent),
                    egui::StrokeKind::Inside,
                );
                painter.galley(pill_rect.min + pad, galley, p.text_primary);
                out.rect = tile_rect;
            }
            CardMediaKind::AnimatedGif | CardMediaKind::StaticImage if is_expanded => {
                let expanded_kind = if matches!(self.kind, CardMediaKind::AnimatedGif) {
                    ExpandedMediaKind::AnimatedGif
                } else {
                    ExpandedMediaKind::StaticImage
                };
                let fit_dims = compute_fitted_expanded_image_dims(ow, oh, avail_w, avail_h);
                let exp = show_expanded_media(
                    ui,
                    ExpandedMediaParams {
                        id_hash: self.id_hash,
                        hit_id: media_hit_id,
                        hscroll_salt_prefix: "scry_egui_media_hscroll",
                        zoom_btn_salt_prefix: "scry_egui_media_zoom_btn",
                        tab_id: effective_tid,
                        kind: expanded_kind,
                        thumbnail_key: self.thumbnail_key.as_ref(),
                        full_key: self.full_key.as_ref(),
                        natural_dims: (ow, oh),
                        avail_w,
                        avail_h,
                        fit_dims,
                        placeholder_dims: None,
                        is_full_resolution_requested: self.expansion_mode.is_full_resolution(),
                        needs_horizontal_scroll: (ow.max(1) as f32) > avail_w + 0.5,
                        min_hscroll_slot_height: None,
                        show_fallback_loading_badge: true,
                        shift_held,
                        for_screenshot: self.for_screenshot,
                        image_scaling_mode: self.image_scaling_mode,
                    },
                    store,
                    &p,
                );
                out.rect = exp.rect;
                out.zoom_button_rect = exp.zoom_button_rect;
                out.hscroll_active = exp.hscroll_active;
                out.scroll_x = exp.scroll_x;
                out.toggle_zoom_clicked = exp.toggle_zoom_clicked;
                apply_media_click_outcome(exp.click, &mut out);
            }
            CardMediaKind::AnimatedGif | CardMediaKind::StaticImage => {
                let can_shift_zoom = matches!(self.kind, CardMediaKind::StaticImage);
                let resp = if let Some(ref tk) = self.thumbnail_key
                    && store.is_media_available(tk.clone())
                {
                    let ppp = scry_core::clamp_display_scale_factor(ui.ctx().pixels_per_point());
                    let is_oversized_static = matches!(self.kind, CardMediaKind::StaticImage)
                        && self.image_scaling_mode == ImageScalingMode::TiledCpu
                        && store.resolve_full_dimensions(tk).is_some_and(|(sw, sh)| {
                            scry_core::is_oversized_static_thumbnail(
                                sw, sh, thumb_px_w, thumb_px_h, ppp,
                            )
                        });
                    if is_oversized_static {
                        render_static_media_with_scaling(
                            ui,
                            media_hit_id,
                            store,
                            tk,
                            None,
                            Vec2::new(thumb_px_w, thumb_px_h),
                            CornerRadius::same(4),
                            tex_opts,
                            ImageScalingMode::TiledCpu,
                            &p,
                            self.for_screenshot,
                        )
                    } else {
                        let uri = media_key_to_uri(tk);
                        render_exact_media_image(
                            ui,
                            media_hit_id,
                            &uri,
                            Vec2::new(thumb_px_w, thumb_px_h),
                            CornerRadius::same(4),
                            tex_opts,
                            &p,
                        )
                    }
                } else {
                    render_media_placeholder(
                        ui,
                        media_hit_id,
                        thumb_px_w,
                        thumb_px_h,
                        "📷 Loading...",
                        &p,
                    )
                };
                out.rect = resp.rect;
                if let Some(ref badge) = self.corner_badge {
                    let tile_rect = resp.rect;
                    let galley = ui.fonts_mut(|f| {
                        f.layout_no_wrap(
                            badge.clone(),
                            egui::FontId::proportional(10.0),
                            p.text_primary,
                        )
                    });
                    let pad = Vec2::new(5.0, 1.5);
                    let pill_size = galley.size() + pad * 2.0;
                    let pill_min = egui::Pos2::new(
                        tile_rect.left() + 4.0,
                        (tile_rect.bottom() - 4.0 - pill_size.y).max(tile_rect.top() + 2.0),
                    );
                    let pill_rect = Rect::from_min_size(pill_min, pill_size).intersect(tile_rect);
                    let painter = ui.painter_at(tile_rect);
                    painter.rect(
                        pill_rect,
                        CornerRadius::same(3),
                        Color32::from_rgba_unmultiplied(
                            p.bg_surface.r(),
                            p.bg_surface.g(),
                            p.bg_surface.b(),
                            217,
                        ),
                        Stroke::new(1.0, p.border_subtle),
                        egui::StrokeKind::Inside,
                    );
                    painter.galley(pill_rect.min + pad, galley, p.text_primary);
                }
                handle_media_click_response(ui.ctx(), &resp, shift_held, can_shift_zoom, &mut out);
            }
        }

        if out.rect.width() > 0.0 && ui.rect_contains_pointer(out.rect) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        out
    }
}

fn render_exact_media_image(
    ui: &mut Ui,
    hit_id: Id,
    uri: &str,
    exact_size: Vec2,
    corner_radius: CornerRadius,
    tex_opts: egui::TextureOptions,
    p: &AppPalette,
) -> egui::Response {
    render_exact_media_image_with_fallback(
        ui,
        hit_id,
        uri,
        None,
        exact_size,
        corner_radius,
        tex_opts,
        p,
    )
}

struct TiledDrawSpec {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    tex_id: egui::TextureId,
}

fn upload_or_reuse_tiled_cpu_draws(
    ctx: &egui::Context,
    key: &MediaKey,
    phys_w: u32,
    phys_h: u32,
    epoch: scry_runtime::MediaCacheEpoch,
    tiled: &scry_runtime::TiledRgbaImage,
) -> Option<(u32, u32, Vec<TiledDrawSpec>)> {
    let cache = tiled_cpu_textures_for(ctx);
    let cache_key = (key.clone(), phys_w, phys_h);
    let mut guard = cache.lock().ok()?;
    guard.tick = guard.tick.wrapping_add(1);
    let tick = guard.tick;
    let needs_upload = guard
        .entries
        .get(&cache_key)
        .is_none_or(|e| e.epoch != epoch);
    if needs_upload {
        let mut handles = Vec::with_capacity(tiled.tiles.len());
        for (idx, tile) in tiled.tiles.iter().enumerate() {
            let expected_len = (tile.width as usize)
                .saturating_mul(tile.height as usize)
                .saturating_mul(4);
            if tile.width == 0 || tile.height == 0 || tile.rgba.len() != expected_len {
                continue;
            }
            let color_img = egui::ColorImage::from_rgba_unmultiplied(
                [tile.width as usize, tile.height as usize],
                &tile.rgba,
            );
            let tex = ctx.load_texture(
                format!(
                    "scry_tiled_{}_{}x{}_{}",
                    media_key_to_uri(key),
                    phys_w,
                    phys_h,
                    idx
                ),
                color_img,
                egui::TextureOptions::LINEAR,
            );
            handles.push(EguiTiledCpuTile {
                x: tile.x,
                y: tile.y,
                width: tile.width,
                height: tile.height,
                handle: tex,
            });
        }
        guard.entries.insert(
            cache_key.clone(),
            EguiTiledCpuEntry {
                epoch,
                physical_width: tiled.physical_width,
                physical_height: tiled.physical_height,
                tiles: handles,
                last_used: tick,
            },
        );
        while guard.entries.len() > MAX_EGUI_TILED_CPU_TEXTURES {
            if let Some(evict_key) = guard
                .entries
                .iter()
                .filter(|(k, _)| *k != &cache_key)
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone())
            {
                guard.entries.remove(&evict_key);
            } else {
                break;
            }
        }
    } else if let Some(entry) = guard.entries.get_mut(&cache_key) {
        entry.last_used = tick;
    }
    let entry = guard.entries.get(&cache_key)?;
    Some((
        entry.physical_width,
        entry.physical_height,
        entry
            .tiles
            .iter()
            .map(|t| TiledDrawSpec {
                x: t.x,
                y: t.y,
                width: t.width,
                height: t.height,
                tex_id: t.handle.id(),
            })
            .collect(),
    ))
}

/// Attempts to paint a `TiledCpu`-resampled static image filling `draw_rect` (clipped to
/// `clip_rect`). Returns `true` if tiles were ready and painted; returns `false` (and schedules
/// a repaint in live mode) while background resampling is in flight.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_tiled_cpu_image_in_rect(
    ui: &mut Ui,
    store: &MediaStore,
    key: &MediaKey,
    draw_rect: Rect,
    clip_rect: Rect,
    corner_radius: CornerRadius,
    for_screenshot: bool,
) -> bool {
    let ppp = scry_core::clamp_display_scale_factor(ui.ctx().pixels_per_point());
    let phys_w = (draw_rect.width() * ppp).round().max(1.0) as u32;
    let phys_h = (draw_rect.height() * ppp).round().max(1.0) as u32;
    let resolved = if for_screenshot {
        store.resolve_tiled_rgba_with_epoch(key, phys_w, phys_h)
    } else {
        store.peek_or_enqueue_tiled_rgba_with_epoch(key, phys_w, phys_h)
    };
    let Some((epoch, tiled)) = resolved else {
        if !for_screenshot {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        }
        return false;
    };
    if !draw_rect.intersects(clip_rect) {
        return true;
    }
    if let Some((pw, ph, tiles)) =
        upload_or_reuse_tiled_cpu_draws(ui.ctx(), key, phys_w, phys_h, epoch, &tiled)
    {
        let sx = (pw.max(1) as f32) / draw_rect.width().max(1.0);
        let sy = (ph.max(1) as f32) / draw_rect.height().max(1.0);
        let single_radius = if tiles.len() == 1 {
            corner_radius
        } else {
            CornerRadius::ZERO
        };
        let eff_clip = clip_rect.intersect(ui.clip_rect());
        let mut clipped_ui = ui.new_child(egui::UiBuilder::new().max_rect(eff_clip));
        clipped_ui.set_clip_rect(eff_clip);
        for tile in tiles {
            let tile_rect = Rect::from_min_size(
                egui::Pos2::new(
                    draw_rect.min.x + (tile.x as f32) / sx,
                    draw_rect.min.y + (tile.y as f32) / sy,
                ),
                Vec2::new((tile.width as f32) / sx, (tile.height as f32) / sy),
            );
            if !tile_rect.intersects(eff_clip) {
                continue;
            }
            Image::from_texture((tile.tex_id, tile_rect.size()))
                .fit_to_exact_size(tile_rect.size())
                .maintain_aspect_ratio(false)
                .corner_radius(single_radius)
                .paint_at(&clipped_ui, tile_rect);
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_static_media_with_scaling(
    ui: &mut Ui,
    hit_id: Id,
    store: &MediaStore,
    key: &MediaKey,
    fallback_uri: Option<&str>,
    exact_size: Vec2,
    corner_radius: CornerRadius,
    tex_opts: egui::TextureOptions,
    scaling_mode: ImageScalingMode,
    p: &AppPalette,
    for_screenshot: bool,
) -> egui::Response {
    if scaling_mode == ImageScalingMode::TiledCpu {
        let (rect, _) = ui.allocate_exact_size(exact_size, Sense::hover());
        let resp = ui.interact(rect, hit_id, Sense::click());
        if ui.is_rect_visible(rect) {
            ui.painter_at(rect)
                .rect_filled(rect, corner_radius, p.bg_input);
            if paint_tiled_cpu_image_in_rect(
                ui,
                store,
                key,
                rect,
                rect,
                corner_radius,
                for_screenshot,
            ) {
                return resp;
            }
            // Tiles still warming off-thread: paint fallback URI into `rect` so no blank flash.
            let uri = media_key_to_uri(key);
            let mut img = Image::from_uri(uri)
                .texture_options(tex_opts)
                .fit_to_exact_size(exact_size)
                .maintain_aspect_ratio(false)
                .corner_radius(corner_radius)
                .show_loading_spinner(false);
            if let Some(fb) = fallback_uri
                && !matches!(img.load_for_size(ui.ctx(), exact_size), Ok(egui::load::TexturePoll::Ready { .. }))
            {
                img = Image::from_uri(fb.to_string())
                    .texture_options(tex_opts)
                    .fit_to_exact_size(exact_size)
                    .maintain_aspect_ratio(false)
                    .corner_radius(corner_radius)
                    .show_loading_spinner(false);
            }
            img.paint_at(ui, rect);
        }
        return resp;
    }

    let uri = media_key_to_uri(key);
    render_exact_media_image_with_fallback(
        ui,
        hit_id,
        &uri,
        fallback_uri,
        exact_size,
        corner_radius,
        tex_opts,
        p,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_streamed_gif_media(
    ui: &mut Ui,
    hit_id: Id,
    store: &MediaStore,
    tab_id: Option<TabId>,
    key: &MediaKey,
    fallback_uri: Option<&str>,
    exact_size: Vec2,
    corner_radius: CornerRadius,
    tex_opts: egui::TextureOptions,
    p: &AppPalette,
    for_screenshot: bool,
) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(exact_size, Sense::hover());
    let resp = ui.interact(rect, hit_id, Sense::click());
    if ui.is_rect_visible(rect) {
        ui.painter_at(rect).rect_filled(rect, corner_radius, p.bg_input);
        if let Some((seq, frame, next_delay)) = store.poll_gif_stream_frame(tab_id, key) {
            let gif_map = streaming_gif_textures_for(ui.ctx());
            let mut tex_id_opt = None;
            if let Ok(mut guard) = gif_map.lock() {
                let needs_upload = guard
                    .get(key)
                    .is_none_or(|(cached_seq, _)| *cached_seq != seq);
                if needs_upload {
                    let color_img = egui::ColorImage::from_rgba_unmultiplied(
                        [frame.width.max(1) as usize, frame.height.max(1) as usize],
                        &frame.rgba,
                    );
                    if let Some((cached_seq, tex)) = guard.get_mut(key) {
                        tex.set(color_img, tex_opts);
                        *cached_seq = seq;
                        tex_id_opt = Some(tex.id());
                    } else {
                        let tex = ui.ctx().load_texture(
                            format!("scry_gif_ring_{}", media_key_to_uri(key)),
                            color_img,
                            tex_opts,
                        );
                        let id = tex.id();
                        guard.insert(key.clone(), (seq, tex));
                        tex_id_opt = Some(id);
                    }
                } else if let Some((_, tex)) = guard.get(key) {
                    tex_id_opt = Some(tex.id());
                }
            }
            if let Some(tex_id) = tex_id_opt {
                Image::from_texture((tex_id, exact_size))
                    .fit_to_exact_size(exact_size)
                    .maintain_aspect_ratio(false)
                    .corner_radius(corner_radius)
                    .paint_at(ui, rect);
            }
            if !for_screenshot {
                ui.ctx().request_repaint_after(next_delay);
            }
        } else if let Some(fb) = fallback_uri {
            Image::from_uri(fb.to_string())
                .texture_options(tex_opts)
                .fit_to_exact_size(exact_size)
                .maintain_aspect_ratio(false)
                .corner_radius(corner_radius)
                .show_loading_spinner(false)
                .paint_at(ui, rect);
            if !for_screenshot {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(20));
            }
        } else if !for_screenshot {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(20));
        }
    }
    resp
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_exact_media_image_with_fallback(
    ui: &mut Ui,
    hit_id: Id,
    uri: &str,
    fallback_uri: Option<&str>,
    exact_size: Vec2,
    corner_radius: CornerRadius,
    tex_opts: egui::TextureOptions,
    p: &AppPalette,
) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(exact_size, Sense::hover());
    let resp = ui.interact(rect, hit_id, Sense::click());
    if ui.is_rect_visible(rect) {
        ui.painter_at(rect).rect_filled(rect, corner_radius, p.bg_input);
        let primary_img = Image::from_uri(uri.to_string())
            .texture_options(tex_opts)
            .fit_to_exact_size(exact_size)
            .maintain_aspect_ratio(false)
            .corner_radius(corner_radius)
            .show_loading_spinner(false);
        let ready_slot = Id::unique(("scry_egui_media_ready_uri", hit_id));
        let primary_ready = matches!(
            primary_img.load_for_size(ui.ctx(), exact_size),
            Ok(egui::load::TexturePoll::Ready { .. })
        );
        if primary_ready {
            ui.ctx()
                .data_mut(|d| d.insert_temp(ready_slot, uri.to_string()));
            primary_img.paint_at(ui, rect);
        } else {
            let already_rendered_primary = ui
                .ctx()
                .data(|d| d.get_temp::<String>(ready_slot))
                .is_some_and(|prev| prev == uri);
            if !already_rendered_primary
                && let Some(fb) = fallback_uri.filter(|&fb| fb != uri)
            {
                Image::from_uri(fb.to_string())
                    .texture_options(tex_opts)
                    .fit_to_exact_size(exact_size)
                    .maintain_aspect_ratio(false)
                    .corner_radius(corner_radius)
                    .show_loading_spinner(false)
                    .paint_at(ui, rect);
                ui.ctx().request_repaint();
            } else {
                primary_img.paint_at(ui, rect);
            }
        }
    }
    resp
}

pub(crate) fn render_media_placeholder(
    ui: &mut Ui,
    hit_id: Id,
    w: f32,
    h: f32,
    label: &str,
    p: &AppPalette,
) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let resp = ui.interact(rect, hit_id, Sense::click());
    let painter = ui.painter_at(rect);
    painter.rect(
        rect,
        CornerRadius::same(4),
        p.bg_input,
        Stroke::new(1.0, p.border_subtle),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(11.0),
        p.text_muted,
    );
    let _ = Align::Center;
    resp
}

fn apply_media_click_outcome(outcome: MediaClickOutcome, out: &mut CardMediaResponse) {
    match outcome {
        MediaClickOutcome::None => {}
        MediaClickOutcome::Primary => out.toggle_expand_clicked = true,
        MediaClickOutcome::ShiftZoom => out.toggle_zoom_clicked = true,
        MediaClickOutcome::Secondary => out.secondary_clicked = true,
    }
}

fn handle_media_click_response(
    ctx: &egui::Context,
    resp: &egui::Response,
    shift_held: bool,
    can_shift_zoom: bool,
    out: &mut CardMediaResponse,
) {
    let outcome = classify_media_click(ctx, resp, shift_held, can_shift_zoom);
    apply_media_click_outcome(outcome, out);
}

#[cfg(test)]
mod tiled_cpu_tests {
    use super::*;
    use crate::theme::DARK_PALETTE;

    #[test]
    fn egui_tiled_cpu_caches_tiles_skips_direct_gpu_and_purges_private_keys() {
        let ctx = egui::Context::default();
        let store = MediaStore::new();
        install_scry_image_loaders(&ctx, store.private_bytes().clone());

        let img = image::RgbaImage::from_pixel(128, 128, image::Rgba([64, 128, 192, 255]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("encode png");
        let key = MediaKey::ephemeral("egui_tiled_cpu_test_priv");
        store.store_private_bytes(&key, png);

        let screen = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(400.0, 400.0));

        // 1. DirectGpu mode must NOT populate EguiTiledCpuTextureCache.
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = render_static_media_with_scaling(
                        ui,
                        Id::unique("test_direct_gpu"),
                        &store,
                        &key,
                        None,
                        Vec2::new(64.0, 64.0),
                        CornerRadius::ZERO,
                        trilinear_mipmap_texture_options(),
                        ImageScalingMode::DirectGpu,
                        &DARK_PALETTE,
                        true,
                    );
                });
            },
        );
        out.textures_delta.clear();
        assert!(
            tiled_cpu_textures_for(&ctx)
                .lock()
                .expect("lock")
                .entries
                .is_empty(),
            "DirectGpu must bypass EguiTiledCpuTextureCache"
        );

        // 2. TiledCpu mode (for_screenshot = true resolves synchronously) populates cache.
        let mut out2 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                predicted_dt: 0.016,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = render_static_media_with_scaling(
                        ui,
                        Id::unique("test_tiled_cpu"),
                        &store,
                        &key,
                        None,
                        Vec2::new(64.0, 64.0),
                        CornerRadius::ZERO,
                        trilinear_mipmap_texture_options(),
                        ImageScalingMode::TiledCpu,
                        &DARK_PALETTE,
                        true,
                    );
                });
            },
        );
        out2.textures_delta.clear();
        assert_eq!(
            tiled_cpu_textures_for(&ctx)
                .lock()
                .expect("lock")
                .entries
                .len(),
            1,
            "TiledCpu must populate EguiTiledCpuTextureCache"
        );

        // 3. forget_private_media_keys evicts the private key from EguiTiledCpuTextureCache.
        let mut purged = HashSet::new();
        purged.insert(key);
        forget_private_media_keys(&ctx, &purged);
        assert!(
            tiled_cpu_textures_for(&ctx)
                .lock()
                .expect("lock")
                .entries
                .is_empty(),
            "forget_private_media_keys must purge private TiledCpu textures"
        );
    }
}
