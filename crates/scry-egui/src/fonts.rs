//! System UI typography via [`system_fonts`], 4-bin sub-pixel glyph positioning, light vertical
//! stem hinting, linear glyph coverage, and premultiplied-`Lanczos3` bitmap-emoji rasterization
//! for [`scry_egui`].
//!
//! Why this module exists:
//! 1. `egui`'s built-in `FontDefinitions::default()` ships `Ubuntu-Light` (`300`-weight Light)
//!    paired with `TwoCoverageMinusCoverageSq` dark-mode stem fattening. Meanwhile, raw OS
//!    `sans-serif` aliases on Linux often map to `Liberation Sans` (a `1.15x` tight-leading Arial
//!    metric clone), and disabling sub-pixel binning snaps glyph X positions to whole pixels (`±0.5`px
//!    inter-letter kerning jitter).
//! 2. [`system_fonts`] (the locale-aware system font discovery engine underlying
//!    `egui-system-fonts`, compatible with `egui` `0.37` without `ehttp`) resolves clean Regular
//!    (`400`-weight) humanist UI fonts (`Open Sans`, `Noto Sans`, `Segoe UI`, `SF Pro Text`, plus
//!    locale-prioritized CJK/Cyrillic families) and `Noto Sans Mono` monospace fallbacks.
//! 3. Pairing `400`-weight system fonts with 4-bin horizontal sub-pixel positioning
//!    (`subpixel_binning: true`), light vertical-only hinting (`SmoothHinting { light: true,
//!    symmetric_rendering: true, preserve_linear_metrics: true }`), and uninflated linear alpha
//!    coverage (`FontColorTransferFunction::Off`) reproduces natural inter-letter kerning and true
//!    `400`-weight stem density across dark and light palettes.
//! 4. On Linux/macOS, color emoji fonts such as `NotoColorEmoji.ttf` store a single high-resolution
//!    `CBDT`/`sbix` PNG bitmap strike (`109`ppem) without vector outlines. [`install_scry_fonts`]
//!    registers an idempotent [`GlyphRasterizer`] that downscales bitmap color emojis via
//!    premultiplied-RGBA `Lanczos3` resampling.

use std::sync::{Arc, OnceLock};

use egui::epaint::text::{
    Blob, FontData, FontDefinitions, FontFamily, FontInsert, FontPriority, FontTweak, GlyphBitmap,
    GlyphRasterizer, GlyphRasterizerRequest, HintingTarget, InsertFontFamily, RasterizedGlyph,
    SmoothHinting, has_emoji_presentation,
};
use egui::{Color32, ColorImage, Id};
use fontique::{
    Collection, CollectionOptions, GenericFamily, QueryFamily, QueryFont, QueryStatus, SourceCache,
    SourceCacheOptions,
};
use image::{RgbaImage, imageops::FilterType};
use skrifa::MetadataProvider as _;
use skrifa::bitmap::{BitmapData, Origin};
pub use system_fonts::{FontPreset, FontRegion, FontStyle};

const CRISP_EMOJI_RASTERIZER_KEY: &str = "scry_egui::CrispBitmapEmojiRasterizer";

#[derive(Clone)]
struct DiscoveredFontBlob {
    key: String,
    bytes: Arc<Vec<u8>>,
    index: u32,
}

struct CachedPlatformFonts {
    sans_chain: Vec<DiscoveredFontBlob>,
    mono_regular: Option<DiscoveredFontBlob>,
    bitmap_emoji: Option<Arc<BitmapEmojiFont>>,
    system_provider: Arc<egui_system_font_provider::SystemFontProvider>,
}

struct BitmapEmojiFont {
    bytes: Arc<Vec<u8>>,
    index: u32,
    harf_font: harfrust::Font,
}

impl BitmapEmojiFont {
    fn from_blob(blob: DiscoveredFontBlob) -> Option<Self> {
        let font_ref = skrifa::FontRef::from_index(blob.bytes.as_slice(), blob.index).ok()?;
        if font_ref.bitmap_strikes().is_empty() {
            return None;
        }
        let dyn_bytes: Arc<dyn AsRef<[u8]> + Send + Sync> = blob.bytes.clone();
        let harf_font = harfrust::Font::new(dyn_bytes, blob.index)?;
        Some(Self {
            bytes: blob.bytes,
            index: blob.index,
            harf_font,
        })
    }

    fn rasterize_cluster(&self, req: &GlyphRasterizerRequest<'_>) -> Option<RasterizedGlyph> {
        if !should_rasterize_as_color_emoji(req.cluster) {
            return None;
        }
        let font_size_px = req.font_size_px;
        if !font_size_px.is_finite() || font_size_px < 1.0 {
            return None;
        }

        let font_ref = skrifa::FontRef::from_index(self.bytes.as_slice(), self.index).ok()?;
        let glyph_id = resolve_cluster_glyph_id(&self.harf_font, req.cluster)?;
        let strikes = font_ref.bitmap_strikes();
        let bmp = strikes.glyph_for_size(skrifa::instance::Size::new(font_size_px), glyph_id)?;

        let rgba = decode_bitmap_glyph_rgba(&bmp.data, bmp.width, bmp.height)?;
        let (src_w, src_h) = rgba.dimensions();
        if src_w == 0 || src_h == 0 {
            return None;
        }

        let ppem_y = if bmp.ppem_y > 0.0 {
            bmp.ppem_y
        } else {
            src_h as f32
        };
        let scale = (font_size_px / ppem_y).clamp(0.01, 8.0);
        let dst_w = ((src_w as f32) * scale).round().clamp(1.0, 1024.0) as u32;
        let dst_h = ((src_h as f32) * scale).round().clamp(1.0, 1024.0) as u32;

        let premul_src = to_premultiplied_rgba(&rgba);
        let resized = if dst_w == src_w && dst_h == src_h {
            premul_src
        } else {
            let mut out = image::imageops::resize(&premul_src, dst_w, dst_h, FilterType::Lanczos3);
            clamp_premultiplied_channels(&mut out);
            out
        };

        let (cropped_pixels, crop_size, min_x, min_y) = crop_premultiplied_non_empty(&resized)?;

        let offset_x_px = (bmp.inner_bearing_x * scale).round() + (min_x as f32);
        let uncropped_top_px = match bmp.placement_origin {
            Origin::TopLeft => -(bmp.inner_bearing_y * scale),
            Origin::BottomLeft => -(bmp.inner_bearing_y * scale) - (dst_h as f32),
        };
        let offset_y_px = uncropped_top_px.round() + (min_y as f32);

        let raw_adv = bmp
            .advance
            .filter(|&a| a > 0.0)
            .map(|a| a * scale)
            .unwrap_or_else(|| (dst_w as f32).max(font_size_px));
        let advance_px = raw_adv.round().max(1.0);

        Some(RasterizedGlyph {
            bitmap: GlyphBitmap {
                image: ColorImage::new(crop_size, cropped_pixels),
                offset_px: egui::vec2(offset_x_px, offset_y_px),
                is_color: true,
            },
            advance_px,
        })
    }
}

fn should_rasterize_as_color_emoji(cluster: &str) -> bool {
    if cluster.is_empty() || cluster.is_ascii() {
        return false;
    }
    // Explicit text presentation selector (U+FE0E) always opts out of color emoji.
    if cluster.chars().any(|c| c == '\u{FE0E}') {
        return false;
    }
    if has_emoji_presentation(cluster) {
        return true;
    }
    // Pictographic UI icons in Supplemental Symbols & Pictographs / Miscellaneous Symbols &
    // Pictographs (e.g. `🖼` U+1F5BC, `🗑` U+1F5D1, `🕶` U+1F576) lack Emoji_Presentation=Yes
    // without U+FE0F, yet sit directly beside `📷`/`📸`/`📁`/`📌` in toolbars and post headers.
    cluster
        .chars()
        .any(|c| ('\u{1F300}'..='\u{1FAF8}').contains(&c))
}

fn resolve_cluster_glyph_id(
    harf_font: &harfrust::Font,
    cluster: &str,
) -> Option<skrifa::GlyphId> {
    // Strip presentation variation selectors when shaping against color bitmap fonts whose `cmap`
    // maps base codepoints directly (e.g. `🕶️` -> `🕶`) if the full cluster leaves `.notdef`s.
    if let Some(gid) = shape_single_glyph_id(harf_font, cluster) {
        return Some(gid);
    }
    if cluster.contains('\u{FE0F}') {
        let stripped: String = cluster.chars().filter(|&c| c != '\u{FE0F}').collect();
        if !stripped.is_empty() {
            return shape_single_glyph_id(harf_font, &stripped);
        }
    }
    None
}

fn shape_single_glyph_id(harf_font: &harfrust::Font, text: &str) -> Option<skrifa::GlyphId> {
    let shaper = harfrust::ShaperFont::new(harf_font);
    let mut buffer = harfrust::Buffer::new();
    buffer.push_str(text);
    buffer.guess_segment_properties();
    harfrust::shape(&shaper, &mut buffer, harfrust::ShapeOptions::default()).ok()?;
    let infos = buffer.glyph_infos();
    if infos.len() != 1 {
        return None;
    }
    let gid = skrifa::GlyphId::new(infos[0].glyph_id);
    (gid != skrifa::GlyphId::NOTDEF).then_some(gid)
}

fn decode_bitmap_glyph_rgba(data: &BitmapData<'_>, width: u32, height: u32) -> Option<RgbaImage> {
    match data {
        BitmapData::Png(bytes) => image::load_from_memory(bytes)
            .ok()
            .map(image::DynamicImage::into_rgba8),
        BitmapData::Bgra(bytes) => {
            let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
            if bytes.len() < expected {
                return None;
            }
            let mut rgba = Vec::with_capacity(expected);
            for &[b, g, r, a] in bytes[..expected].as_chunks::<4>().0 {
                // OpenType CBDT 32-bit raw bitmaps store BGRA premultiplied or straight bytes.
                rgba.extend_from_slice(&[r, g, b, a]);
            }
            RgbaImage::from_raw(width, height, rgba)
        }
        BitmapData::Mask(_) => None,
    }
}

fn to_premultiplied_rgba(src: &RgbaImage) -> RgbaImage {
    let mut out = src.clone();
    for px in out.pixels_mut() {
        let a = px.0[3] as u16;
        px.0[0] = ((px.0[0] as u16 * a + 127) / 255) as u8;
        px.0[1] = ((px.0[1] as u16 * a + 127) / 255) as u8;
        px.0[2] = ((px.0[2] as u16 * a + 127) / 255) as u8;
    }
    out
}

fn clamp_premultiplied_channels(img: &mut RgbaImage) {
    for px in img.pixels_mut() {
        let a = px.0[3];
        px.0[0] = px.0[0].min(a);
        px.0[1] = px.0[1].min(a);
        px.0[2] = px.0[2].min(a);
    }
}

fn crop_premultiplied_non_empty(
    img: &RgbaImage,
) -> Option<(Vec<Color32>, [usize; 2], u32, u32)> {
    let (w, h) = img.dimensions();
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;

    for y in 0..h {
        for x in 0..w {
            if img.get_pixel(x, y).0[3] != 0 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x + 1);
                max_y = max_y.max(y + 1);
            }
        }
    }
    if max_x <= min_x || max_y <= min_y {
        return None;
    }

    let cw = (max_x - min_x) as usize;
    let ch = (max_y - min_y) as usize;
    let mut pixels = Vec::with_capacity(cw * ch);
    for y in min_y..max_y {
        for x in min_x..max_x {
            let [r, g, b, a] = img.get_pixel(x, y).0;
            pixels.push(Color32::from_rgba_premultiplied(
                r.min(a),
                g.min(a),
                b.min(a),
                a,
            ));
        }
    }
    Some((pixels, [cw, ch], min_x, min_y))
}

fn has_usable_glyphs(fref: &skrifa::FontRef<'_>, require_outline: bool) -> bool {
    let cmap = fref.charmap();
    if let Some(gid) = cmap.map('M').filter(|&g| g != skrifa::GlyphId::NOTDEF)
        && (!require_outline || fref.outline_glyphs().get(gid).is_some())
    {
        return true;
    }
    cmap.mappings()
        .filter(|&(_, gid)| gid != skrifa::GlyphId::NOTDEF)
        .take(64)
        .any(|(_, gid)| !require_outline || fref.outline_glyphs().get(gid).is_some())
}

fn resolve_face_index_in_bytes(
    bytes: &[u8],
    target_family: &str,
    require_outline: bool,
) -> Option<u32> {
    let f0 = skrifa::FontRef::from_index(bytes, 0).ok()?;
    if skrifa::FontRef::from_index(bytes, 1).is_err() {
        return has_usable_glyphs(&f0, require_outline).then_some(0);
    }
    let mut first_valid: Option<u32> = None;
    for idx in 0..32_u32 {
        let Ok(fref) = skrifa::FontRef::from_index(bytes, idx) else {
            break;
        };
        if !has_usable_glyphs(&fref, require_outline) {
            continue;
        }
        if first_valid.is_none() {
            first_valid = Some(idx);
        }
        let matches_family = fref
            .localized_strings(skrifa::string::StringId::FAMILY_NAME)
            .any(|s| {
                s.chars()
                    .map(|c| c.to_ascii_lowercase())
                    .eq(target_family.chars().map(|c| c.to_ascii_lowercase()))
            });
        if matches_family {
            return Some(idx);
        }
    }
    first_valid
}

fn load_found_font_blob(
    found: system_fonts::FoundFont,
    require_outline: bool,
) -> Option<DiscoveredFontBlob> {
    let bytes = match found.source {
        system_fonts::FoundFontSource::Path(path) => std::fs::read(path).ok()?,
        system_fonts::FoundFontSource::Bytes(b) => b.as_ref().to_vec(),
    };
    let index = resolve_face_index_in_bytes(&bytes, &found.family, require_outline)?;
    Some(DiscoveredFontBlob {
        key: format!("scry-{}", found.key),
        bytes: Arc::new(bytes),
        index,
    })
}

fn primary_sans_preset_groups_for_locale() -> Vec<FontPreset> {
    let region = system_fonts::system_locale()
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(system_fonts::region_from_locale)
        .unwrap_or(FontRegion::Latin);
    let mut groups = vec![FontPreset::Custom(vec!["Open Sans".to_string()])];
    match region {
        FontRegion::Korean => groups.push(FontPreset::Korean),
        FontRegion::Japanese => groups.push(FontPreset::Japanese),
        FontRegion::SimplifiedChinese => groups.push(FontPreset::SimplifiedChinese),
        FontRegion::TraditionalChinese => groups.push(FontPreset::TraditionalChinese),
        FontRegion::Cyrillic => groups.push(FontPreset::Cyrillic),
        _ => {}
    }
    groups.push(FontPreset::Latin);
    groups
}

fn discover_sans_chain_via_system_fonts() -> Vec<DiscoveredFontBlob> {
    let mut out: Vec<DiscoveredFontBlob> = Vec::new();
    let mut seen_families = std::collections::HashSet::<String>::new();
    for group in primary_sans_preset_groups_for_locale() {
        for found in system_fonts::find_from_presets([group], FontStyle::Sans) {
            let fam_lower = found.family.to_ascii_lowercase();
            if seen_families.contains(&fam_lower) {
                continue;
            }
            if let Some(mut blob) = load_found_font_blob(found, true) {
                seen_families.insert(fam_lower.clone());
                blob.key = format!("scry-system-sans-{}-{}", out.len(), fam_lower.replace(' ', "-"));
                out.push(blob);
                break;
            }
        }
    }
    out
}

fn discover_mono_via_system_fonts() -> Option<DiscoveredFontBlob> {
    let mono_preset = FontPreset::Custom(vec![
        "Noto Sans Mono".to_string(),
        "JetBrains Mono".to_string(),
        "DejaVu Sans Mono".to_string(),
        "Liberation Mono".to_string(),
        "SF Mono".to_string(),
        "Cascadia Mono".to_string(),
        "Consolas".to_string(),
    ]);
    for found in system_fonts::find_from_presets([mono_preset], FontStyle::Sans) {
        if let Some(mut blob) = load_found_font_blob(found, true) {
            blob.key = "scry-system-mono".to_string();
            return Some(blob);
        }
    }
    None
}

fn discover_bitmap_emoji_via_system_fonts() -> Option<Arc<BitmapEmojiFont>> {
    let emoji_preset = FontPreset::Custom(vec![
        "Noto Color Emoji".to_string(),
        "Apple Color Emoji".to_string(),
    ]);
    for found in system_fonts::find_from_presets([emoji_preset], FontStyle::Sans) {
        let bytes = match found.source {
            system_fonts::FoundFontSource::Path(path) => std::fs::read(path).ok(),
            system_fonts::FoundFontSource::Bytes(b) => Some(b.as_ref().to_vec()),
        };
        let Some(bytes) = bytes else {
            continue;
        };
        let candidate = DiscoveredFontBlob {
            key: "scry-bitmap-emoji".to_string(),
            bytes: Arc::new(bytes),
            index: 0,
        };
        if let Some(emoji_font) = BitmapEmojiFont::from_blob(candidate) {
            return Some(Arc::new(emoji_font));
        }
    }
    None
}

fn query_first_matching_font(
    collection: &mut Collection,
    source_cache: &mut SourceCache,
    generic: GenericFamily,
    key: &str,
    test_char: char,
    require_outline: bool,
) -> Option<DiscoveredFontBlob> {
    let mut query = collection.query(source_cache);
    query.set_families([QueryFamily::Generic(generic)]);
    let mut matched: Option<QueryFont> = None;
    query.matches_with(|font| {
        let ok = skrifa::FontRef::from_index(font.blob.data(), font.index)
            .ok()
            .is_some_and(|fref| {
                let has_char = fref
                    .charmap()
                    .map(test_char)
                    .is_some_and(|gid| gid != skrifa::GlyphId::NOTDEF);
                if !has_char {
                    return false;
                }
                if require_outline {
                    fref.charmap()
                        .map(test_char)
                        .and_then(|gid| fref.outline_glyphs().get(gid))
                        .is_some()
                } else {
                    true
                }
            });
        if ok {
            matched = Some(font.clone());
            QueryStatus::Stop
        } else {
            QueryStatus::Continue
        }
    });
    let font = matched?;
    Some(DiscoveredFontBlob {
        key: key.to_string(),
        bytes: Arc::new(font.blob.data().to_vec()),
        index: font.index,
    })
}

fn query_bitmap_emoji_font(
    collection: &mut Collection,
    source_cache: &mut SourceCache,
) -> Option<Arc<BitmapEmojiFont>> {
    let mut query = collection.query(source_cache);
    query.set_families([
        QueryFamily::Generic(GenericFamily::Emoji),
        QueryFamily::Named("Noto Color Emoji"),
        QueryFamily::Named("Apple Color Emoji"),
    ]);
    let mut found: Option<BitmapEmojiFont> = None;
    query.matches_with(|font| {
        let candidate = DiscoveredFontBlob {
            key: "scry-bitmap-emoji".to_string(),
            bytes: Arc::new(font.blob.data().to_vec()),
            index: font.index,
        };
        if let Some(emoji_font) = BitmapEmojiFont::from_blob(candidate) {
            found = Some(emoji_font);
            QueryStatus::Stop
        } else {
            QueryStatus::Continue
        }
    });
    found.map(Arc::new)
}

fn platform_fonts() -> &'static CachedPlatformFonts {
    static CACHE: OnceLock<CachedPlatformFonts> = OnceLock::new();
    CACHE.get_or_init(|| {
        let mut sans_chain = discover_sans_chain_via_system_fonts();
        let mut mono_regular = discover_mono_via_system_fonts();
        let mut bitmap_emoji = discover_bitmap_emoji_via_system_fonts();

        if sans_chain.is_empty() || mono_regular.is_none() || bitmap_emoji.is_none() {
            let mut collection = Collection::new(CollectionOptions {
                shared: false,
                system_fonts: true,
            });
            let mut source_cache = SourceCache::new(SourceCacheOptions::default());

            if sans_chain.is_empty()
                && let Some(sans) = query_first_matching_font(
                    &mut collection,
                    &mut source_cache,
                    GenericFamily::SansSerif,
                    "scry-system-sans",
                    'M',
                    true,
                )
            {
                sans_chain.push(sans);
            }
            if mono_regular.is_none() {
                mono_regular = query_first_matching_font(
                    &mut collection,
                    &mut source_cache,
                    GenericFamily::Monospace,
                    "scry-system-mono",
                    'M',
                    true,
                );
            }
            if bitmap_emoji.is_none() {
                bitmap_emoji = query_bitmap_emoji_font(&mut collection, &mut source_cache);
            }
        }

        let system_provider = Arc::new(egui_system_font_provider::SystemFontProvider::new());

        CachedPlatformFonts {
            sans_chain,
            mono_regular,
            bitmap_emoji,
            system_provider,
        }
    })
}

/// Returns balanced [`FontTweak`] settings: light vertical-only stem hinting (preserving true
/// horizontal glyph outlines and linear shaper advances) paired with 4-bin sub-pixel positioning.
pub fn crisp_font_tweak() -> FontTweak {
    FontTweak {
        hinting: Some(true),
        hinting_target: HintingTarget::Smooth(SmoothHinting {
            light: true,
            symmetric_rendering: true,
            preserve_linear_metrics: true,
        }),
        subpixel_binning: Some(true),
        ..Default::default()
    }
}

/// Builds [`FontDefinitions`] promoting Regular (`400`-weight) [`system_fonts`] Sans-Serif and
/// Monospace UI fonts ahead of `egui`'s `Ubuntu-Light` fallback with 4-bin sub-pixel positioning
/// and light vertical hinting across all configured vector fonts.
pub fn build_crisp_font_definitions() -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    let base_tweak = crisp_font_tweak();

    for (name, data) in &mut defs.font_data {
        let mut tweaked = (**data).clone();
        let mut tw = base_tweak.clone();
        // Preserve built-in icon/monochrome-emoji visual scale factors
        if name == "egui-icons" || name == "emoji-icon-font" {
            tw.scale = 0.90;
        } else if name == "NotoEmoji-Regular" {
            tw.scale = 0.86;
        }
        tweaked = tweaked.tweak(tw);
        *data = Arc::new(tweaked);
    }

    let cached = platform_fonts();

    for sans in cached.sans_chain.iter().rev() {
        let blob: Blob = Arc::clone(&sans.bytes) as Blob;
        defs.font_data.insert(
            sans.key.clone(),
            Arc::new(FontData::from_blob(blob, sans.index).tweak(base_tweak.clone())),
        );
        defs.families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, sans.key.clone());
    }

    if let Some(ref mono) = cached.mono_regular {
        let blob: Blob = Arc::clone(&mono.bytes) as Blob;
        defs.font_data.insert(
            mono.key.clone(),
            Arc::new(FontData::from_blob(blob, mono.index).tweak(base_tweak)),
        );
        defs.families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, mono.key.clone());
    }

    defs
}

/// `egui` `0.37` equivalent of `egui_system_fonts::set_auto`: resolves installed system fonts for
/// the active OS locale and `style` via [`system_fonts`], applies [`crisp_font_tweak`], and
/// promotes them to the front of [`FontFamily::Proportional`] while preserving genuine monospace
/// fonts in [`FontFamily::Monospace`].
pub fn set_system_fonts_auto(ctx: &egui::Context, style: FontStyle) -> Vec<String> {
    let (_, _, found_list) = system_fonts::find_for_system_locale(style);
    let mut defs = build_crisp_font_definitions();
    let base_tweak = crisp_font_tweak();
    let mut installed = Vec::new();
    let mut keys = Vec::new();

    for found in found_list {
        let fam = found.family.clone();
        let Some(blob_entry) = load_found_font_blob(found, true) else {
            continue;
        };
        let blob: Blob = Arc::clone(&blob_entry.bytes) as Blob;
        defs.font_data.insert(
            blob_entry.key.clone(),
            Arc::new(FontData::from_blob(blob, blob_entry.index).tweak(base_tweak.clone())),
        );
        keys.push(blob_entry.key);
        installed.push(fam);
    }

    let prop_list = defs.families.entry(FontFamily::Proportional).or_default();
    for key in keys.into_iter().rev() {
        if !prop_list.iter().any(|existing| existing == &key) {
            prop_list.insert(0, key);
        }
    }

    ctx.set_fonts(defs);
    installed
}

/// `egui` `0.37` equivalent of `egui_system_fonts::add_auto`: appends locale-detected system fonts
/// from [`system_fonts`] as lowest-priority fallbacks on `ctx` with [`crisp_font_tweak`].
pub fn add_system_fonts_auto(ctx: &egui::Context, style: FontStyle) {
    let (_, _, found_list) = system_fonts::find_for_system_locale(style);
    let base_tweak = crisp_font_tweak();
    for found in found_list {
        let Some(blob_entry) = load_found_font_blob(found, true) else {
            continue;
        };
        let blob: Blob = Arc::clone(&blob_entry.bytes) as Blob;
        ctx.add_font(FontInsert {
            name: blob_entry.key,
            data: FontData::from_blob(blob, blob_entry.index).tweak(base_tweak.clone()),
            families: vec![InsertFontFamily {
                family: FontFamily::Proportional,
                priority: FontPriority::Lowest,
            }],
        });
    }
}

/// Installs [`system_fonts`]-backed UI fonts, 4-bin sub-pixel positioning, light vertical hinting,
/// linear glyph coverage, integer-point typography defaults, [`egui_system_font_provider::SystemFontProvider`],
/// and the premultiplied-`Lanczos3` bitmap-emoji rasterizer onto `ctx` once per [`egui::Context`].
pub fn install_scry_fonts(ctx: &egui::Context) {
    let flag_id = Id::unique("scry_egui_fonts_installed");
    let already = ctx.data_mut(|d| {
        let v = d.get_temp::<bool>(flag_id).unwrap_or(false);
        if !v {
            d.insert_temp(flag_id, true);
        }
        v
    });
    if already {
        return;
    }

    ctx.set_fonts(build_crisp_font_definitions());

    let cached = platform_fonts();
    ctx.set_font_providers(vec![
        Arc::clone(&cached.system_provider) as Arc<dyn egui::epaint::text::FontProvider>,
    ]);

    if let Some(ref emoji_font) = cached.bitmap_emoji {
        let emoji_arc = Arc::clone(emoji_font);
        let rasterizer =
            GlyphRasterizer::new(CRISP_EMOJI_RASTERIZER_KEY, move |req| {
                emoji_arc.rasterize_cluster(req)
            })
            .with_priority(FontPriority::Highest);
        ctx.add_glyph_rasterizer(rasterizer);
    }

    ctx.all_styles_mut(|style| {
        crate::theme::apply_typography_to_style(style);
        style.visuals.text_options.font_hinting = true;
        style.visuals.text_options.subpixel_binning = true;
        style.visuals.text_options.color_transfer_function =
            egui::epaint::FontColorTransferFunction::Off;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_install_scry_fonts_configures_crisp_typography_and_renders_emojis_and_icons() {
        let tweak = crisp_font_tweak();
        assert_eq!(tweak.subpixel_binning, Some(true));
        assert_eq!(
            tweak.hinting_target,
            HintingTarget::Smooth(SmoothHinting {
                light: true,
                symmetric_rendering: true,
                preserve_linear_metrics: true,
            })
        );

        let ctx = egui::Context::default();
        install_scry_fonts(&ctx);
        // Calling a second time is an idempotent no-op
        install_scry_fonts(&ctx);

        let global_style = ctx.global_style();
        let body_pt = global_style
            .text_styles
            .get(&egui::TextStyle::Body)
            .map(|f| f.size);
        let btn_pt = global_style
            .text_styles
            .get(&egui::TextStyle::Button)
            .map(|f| f.size);
        assert_eq!(body_pt, Some(13.0));
        assert_eq!(btn_pt, Some(13.0));
        assert!(global_style.visuals.text_options.subpixel_binning);
        assert_eq!(
            global_style.visuals.text_options.color_transfer_function,
            egui::epaint::FontColorTransferFunction::Off
        );
        assert_eq!(crate::theme::body_line_height(13.0), 18.0);

        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(640.0, 240.0),
                )),
                ..Default::default()
            },
            |ui| {
                let job_samples = [
                    "📁 Folder  🖼 Gallery  📷 Images  📸 Thread  📌 Sticky  🗑 Deleted  🕶️ Private  🇺🇸",
                    "✏ Reply  ⏱ Auto (30s): ON  ✓ Selected  ✕ Clear  ↩ (You)  ▶ WEBM",
                ];
                for sample in job_samples {
                    let galley = ui.fonts_mut(|f| {
                        f.layout_no_wrap(
                            sample.to_string(),
                            egui::FontId::proportional(13.0),
                            Color32::WHITE,
                        )
                    });
                    assert!(
                        !galley.rows.is_empty() && galley.size().x > 80.0,
                        "sample must lay out non-empty glyphs: {sample}"
                    );
                    let non_space_with_pixels = galley.rows[0]
                        .glyphs
                        .iter()
                        .filter(|g| !g.chr.is_whitespace() && !g.uv_rect.is_nothing())
                        .count();
                    assert!(
                        non_space_with_pixels >= 10,
                        "expected crisp rendered glyphs for {sample}, got {non_space_with_pixels}"
                    );
                }
            },
        );
        output.textures_delta.clear();

        if let Some(ref emoji_font) = platform_fonts().bitmap_emoji {
            for cluster in ["📁", "📷", "📸", "🖼", "🗑", "📌", "🕶️", "🇺🇸"] {
                let res = emoji_font.rasterize_cluster(&GlyphRasterizerRequest {
                    cluster,
                    family: &FontFamily::Proportional,
                    font_size_px: 14.0,
                    subpixel_offset_px: 0.0,
                });
                let glyph =
                    res.unwrap_or_else(|| panic!("expected Lanczos3 bitmap emoji for {cluster}"));
                assert!(glyph.bitmap.is_color);
                assert!(glyph.bitmap.image.width() >= 6 && glyph.bitmap.image.height() >= 6);
                assert!(glyph.advance_px >= 8.0);
            }
        }
    }
}
