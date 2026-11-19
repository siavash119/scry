//! Local `file://` and RAM-only `private://` image/GIF/WebP loaders and trilinear mipmap helpers.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};

use bough_core::MediaKey;
use bough_runtime::SharedPrivateBytes;

/// Custom [`egui::load::BytesLoader`] serving `private://` URIs exclusively from RAM-backed
/// [`SharedPrivateBytes`] so `PrivateTab` and `PrivateWindow` media never touch disk or direct HTTP.
pub struct PrivateMediaBytesLoader {
    private_bytes: SharedPrivateBytes,
    slice_cache: RwLock<HashMap<String, Arc<[u8]>>>,
}

impl PrivateMediaBytesLoader {
    pub fn new(private_bytes: SharedPrivateBytes) -> Self {
        Self {
            private_bytes,
            slice_cache: RwLock::new(HashMap::new()),
        }
    }
}

impl egui::load::BytesLoader for PrivateMediaBytesLoader {
    fn id(&self) -> &str {
        egui::generate_loader_id!(PrivateMediaBytesLoader)
    }

    fn load(&self, _ctx: &egui::Context, uri: &str) -> egui::load::BytesLoadResult {
        let Some(ephem_key) = uri.strip_prefix("private://") else {
            return Err(egui::load::LoadError::NotSupported);
        };
        if let Ok(guard) = self.slice_cache.read()
            && let Some(cached) = guard.get(ephem_key)
        {
            return Ok(egui::load::BytesPoll::Ready {
                size: None,
                bytes: egui::load::Bytes::Shared(Arc::clone(cached)),
                mime: None,
            });
        }
        let raw_arc = self
            .private_bytes
            .read()
            .ok()
            .and_then(|g| g.get(ephem_key).cloned())
            .ok_or_else(|| egui::load::LoadError::Loading("private media missing".to_string()))?;
        let shared_slice: Arc<[u8]> = Arc::from(raw_arc.as_slice());
        if let Ok(mut guard) = self.slice_cache.write() {
            guard.insert(ephem_key.to_string(), Arc::clone(&shared_slice));
        }
        Ok(egui::load::BytesPoll::Ready {
            size: None,
            bytes: egui::load::Bytes::Shared(shared_slice),
            mime: None,
        })
    }

    fn forget(&self, uri: &str) {
        if let Some(ephem_key) = uri.strip_prefix("private://")
            && let Ok(mut guard) = self.slice_cache.write()
        {
            guard.remove(ephem_key);
        }
    }

    fn forget_all(&self) {
        if let Ok(mut guard) = self.slice_cache.write() {
            guard.clear();
        }
    }

    fn byte_size(&self) -> usize {
        self.slice_cache
            .read()
            .ok()
            .map_or(0, |g| g.values().map(|b| b.len()).sum())
    }
}

/// Converts a domain [`MediaKey`] into a local `file://` or RAM-only `private://` `egui` image URI.
pub fn media_key_to_uri(key: &MediaKey) -> String {
    match key {
        MediaKey::Disk(path) => format!("file://{}", path.to_string_lossy()),
        MediaKey::Ephemeral(ephem) => format!("private://{ephem}"),
    }
}

/// Hardware trilinear mipmapped [`egui::TextureOptions`] for sharp downscaled images.
pub fn trilinear_mipmap_texture_options() -> egui::TextureOptions {
    egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))
}

/// Installs `egui_extras` local image/GIF/WebP loaders (with zero HTTP support) plus
/// [`PrivateMediaBytesLoader`] once per [`egui::Context`].
pub fn install_bough_image_loaders(ctx: &egui::Context, private_bytes: SharedPrivateBytes) {
    let flag_id = egui::Id::unique("bough_egui_loaders_installed");
    let already = ctx.data_mut(|d| {
        let v = d.get_temp::<bool>(flag_id).unwrap_or(false);
        if !v {
            d.insert_temp(flag_id, true);
        }
        v
    });
    if !already {
        egui_extras::install_image_loaders(ctx);
        ctx.add_bytes_loader(Arc::new(PrivateMediaBytesLoader::new(private_bytes)));
    }
}

/// Evicts all `private://` textures and byte-loader entries for `purged_keys` from `ctx`.
pub fn forget_private_media_keys(ctx: &egui::Context, purged_keys: &HashSet<MediaKey>) {
    for key in purged_keys {
        let uri = media_key_to_uri(key);
        ctx.forget_image(&uri);
    }
}
