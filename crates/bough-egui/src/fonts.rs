//! Crisp system UI typography, pixel-snapped font hinting, and premultiplied-Lanczos3
//! bitmap-emoji rasterization for [`bough_egui`].
//!
//! Why this module exists:
//! 1. `egui`'s built-in `FontDefinitions::default()` uses `Ubuntu-Light` (300-weight Light) with
//!    sub-pixel fractional binning (`+0.25`/`+0.50`/`+0.75`px) and horizontal linear-metrics
//!    preservation, making `11–14px` UI text look thin and soft compared to native desktop toolkits.
//! 2. On Linux/macOS, color emoji fonts such as `NotoColorEmoji.ttf` store a single high-resolution
//!    `CBDT`/`sbix` PNG bitmap strike (`109`ppem) without vector outlines. `epaint`'s built-in
//!    `vello_cpu` path downscales `109px → 13px` (`~8.5x`) with an un-mipmapped 4-tap bicubic
//!    kernel, skipping ~80% of source pixels and producing severe aliasing on toolbar/post icons.
//!
//! [`install_bough_fonts`] promotes the OS primary Regular (`400`-weight) Sans-Serif and Monospace
//! fonts with full pixel-grid stem hinting, enables built-in vector symbol/monochrome-emoji
//! fallbacks, installs [`egui_system_font_provider::SystemFontProvider`], and registers an
//! idempotent [`GlyphRasterizer`] that downscales bitmap color emojis via premultiplied-RGBA
//! `Lanczos3` resampling.

use std::sync::{Arc, OnceLock};

use egui::epaint::text::{
    Blob, FontData, FontDefinitions, FontFamily, FontPriority, FontTweak, GlyphBitmap,
    GlyphRasterizer, GlyphRasterizerRequest, HintingTarget, RasterizedGlyph, SmoothHinting,
    has_emoji_presentation,
};
use egui::{Color32, ColorImage, Id};
use fontique::{
    Collection, CollectionOptions, GenericFamily, QueryFamily, QueryFont, QueryStatus, SourceCache,
    SourceCacheOptions,
};
use image::{RgbaImage, imageops::FilterType};
use skrifa::MetadataProvider as _;
use skrifa::bitmap::{BitmapData, Origin};

const CRISP_EMOJI_RASTERIZER_KEY: &str = "bough_egui::CrispBitmapEmojiRasterizer";

#[derive(Clone)]
struct DiscoveredFontBlob {
    bytes: Arc<Vec<u8>>,
    index: u32,
}

struct CachedPlatformFonts {
    sans_regular: Option<DiscoveredFontBlob>,
    mono_regular: Option<DiscoveredFontBlob>,
    bitmap_emoji: Option<Arc<BitmapEmojiFont>>,
    system_provider: Arc<egui_system_font_provider::SystemFontProvider>,
}

struct BitmapEmojiFont {
    bytes: Arc<Vec<u8>>,
    index: u32,
}

impl BitmapEmojiFont {
    fn from_blob(blob: DiscoveredFontBlob) -> Option<Self> {
        let font_ref = skrifa::FontRef::from_index(blob.bytes.as_slice(), blob.index).ok()?;
        if font_ref.bitmap_strikes().is_empty() {
            return None;
        }
        Some(Self {
            bytes: blob.bytes,
            index: blob.index,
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
        let glyph_id = resolve_cluster_glyph_id(&font_ref, req.cluster)?;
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
    font_ref: &skrifa::FontRef<'_>,
    cluster: &str,
) -> Option<skrifa::GlyphId> {
    // Strip presentation variation selectors when shaping against color bitmap fonts whose `cmap`
    // maps base codepoints directly (e.g. `🕶️` -> `🕶`) if the full cluster leaves `.notdef`s.
    if let Some(gid) = shape_single_glyph_id(font_ref, cluster) {
        return Some(gid);
    }
    if cluster.contains('\u{FE0F}') {
        let stripped: String = cluster.chars().filter(|&c| c != '\u{FE0F}').collect();
        if !stripped.is_empty() {
            return shape_single_glyph_id(font_ref, &stripped);
        }
    }
    None
}

fn shape_single_glyph_id(font_ref: &skrifa::FontRef<'_>, text: &str) -> Option<skrifa::GlyphId> {
    let shaper_data = harfrust::ShaperData::new(font_ref);
    let shaper = shaper_data.shaper(font_ref).build();
    let mut buffer = harfrust::UnicodeBuffer::new();
    buffer.push_str(text);
    buffer.guess_segment_properties();
    let output = shaper.shape(buffer, harfrust::ShapeOptions::default());
    let infos = output.glyph_infos();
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

fn query_first_matching_font(
    collection: &mut Collection,
    source_cache: &mut SourceCache,
    generic: GenericFamily,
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
        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: true,
        });
        let mut source_cache = SourceCache::new(SourceCacheOptions::default());

        let sans_regular = query_first_matching_font(
            &mut collection,
            &mut source_cache,
            GenericFamily::SansSerif,
            'M',
            true,
        );
        let mono_regular = query_first_matching_font(
            &mut collection,
            &mut source_cache,
            GenericFamily::Monospace,
            'M',
            true,
        );
        let bitmap_emoji = query_bitmap_emoji_font(&mut collection, &mut source_cache);
        let system_provider = Arc::new(egui_system_font_provider::SystemFontProvider::new());

        CachedPlatformFonts {
            sans_regular,
            mono_regular,
            bitmap_emoji,
            system_provider,
        }
    })
}

/// Returns crisp pixel-snapped [`FontTweak`] settings (full vertical + horizontal stem grid-fitting
/// and zero fractional sub-pixel binning).
pub fn crisp_font_tweak() -> FontTweak {
    FontTweak {
        hinting: Some(true),
        hinting_target: HintingTarget::Smooth(SmoothHinting {
            light: false,
            symmetric_rendering: false,
            preserve_linear_metrics: false,
        }),
        subpixel_binning: Some(false),
        ..Default::default()
    }
}

/// Builds crisp [`FontDefinitions`] promoting the OS Regular (`400`-weight) Sans-Serif and
/// Monospace UI fonts ahead of `egui`'s thin `Ubuntu-Light` fallback and applying pixel-grid
/// stem hinting across all configured vector fonts.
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

    if let Some(ref sans) = cached.sans_regular {
        let font_name = "bough-system-sans".to_string();
        let blob: Blob = Arc::clone(&sans.bytes) as Blob;
        defs.font_data.insert(
            font_name.clone(),
            Arc::new(FontData::from_blob(blob, sans.index).tweak(base_tweak.clone())),
        );
        defs.families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, font_name);
    }

    if let Some(ref mono) = cached.mono_regular {
        let font_name = "bough-system-mono".to_string();
        let blob: Blob = Arc::clone(&mono.bytes) as Blob;
        defs.font_data.insert(
            font_name.clone(),
            Arc::new(FontData::from_blob(blob, mono.index).tweak(base_tweak)),
        );
        defs.families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, font_name);
    }

    defs
}

/// Installs crisp UI fonts, integer-point typography defaults, system script fallbacks, and the
/// premultiplied-`Lanczos3` bitmap-emoji rasterizer onto `ctx` once per [`egui::Context`].
pub fn install_bough_fonts(ctx: &egui::Context) {
    let flag_id = Id::unique("bough_egui_fonts_installed");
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
        style.visuals.text_options.subpixel_binning = false;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_install_bough_fonts_configures_crisp_typography_and_renders_emojis_and_icons() {
        let ctx = egui::Context::default();
        install_bough_fonts(&ctx);
        // Calling a second time is an idempotent no-op
        install_bough_fonts(&ctx);

        let body_pt = ctx.global_style().text_styles.get(&egui::TextStyle::Body).map(|f| f.size);
        let btn_pt = ctx.global_style().text_styles.get(&egui::TextStyle::Button).map(|f| f.size);
        assert_eq!(body_pt, Some(13.0));
        assert_eq!(btn_pt, Some(13.0));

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
                let glyph = res.unwrap_or_else(|| panic!("expected Lanczos3 bitmap emoji for {cluster}"));
                assert!(glyph.bitmap.is_color);
                assert!(glyph.bitmap.image.width() >= 6 && glyph.bitmap.image.height() >= 6);
                assert!(glyph.advance_px >= 8.0);
            }
        }
    }
}
