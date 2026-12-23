//! Toolkit-independent `UniversalCardSpec`, `CardMediaSpec`, `CollapsibleMetrics`,
//! `TextMeasurer` shaping hook, and deterministic width/height card geometry math.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use crate::virtual_stream::{CardWidthMode, MediaExpansionMode};

/// Default collapsed toggle label (`"▼ Show Full"`).
pub const DEFAULT_COLLAPSIBLE_EXPAND_LABEL: &str = "▼ Show Full";
/// Default expanded toggle label (`"▲ Collapse"`).
pub const DEFAULT_COLLAPSIBLE_COLLAPSE_LABEL: &str = "▲ Collapse";

/// Default action button label (`"Expand"`) shown on a collapsed filter stub card.
pub const DEFAULT_COLLAPSED_STUB_EXPAND_LABEL: &str = "Expand";
/// Default header pill label (`"Collapse"`) shown alongside [`crate::IconId::VolumeXmark`] on an
/// expanded filter-stub card.
pub const DEFAULT_EXPANDED_STUB_COLLAPSE_LABEL: &str = "Collapse";

/// Base minimum horizontal width (`300.0`px at `1.0x` font scale) required to keep card body text
/// side-by-side to the right of an inline-expanded image.
pub const MIN_SIDE_BY_SIDE_TEXT_WIDTH: f32 = 300.0;

/// Embedded horizontal scrollbar height allowance (`12.0`px = `8.0`px rail + `4.0`px spacing)
/// added below `1:1` full-resolution images wider than the card's inner width.
pub const HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE: f32 = 12.0;

/// Maximum number of media tiles supported in a [`CardMediaGridSpec`] (`4`).
pub const MAX_CARD_MEDIA_GRID_TILES: usize = 4;

/// Default horizontal and vertical pixel gap (`4.0`px) between tiles in a `CardMediaGrid`.
pub const CARD_MEDIA_GRID_GAP: f32 = 4.0;

/// Default maximum pixel height (`320.0`px) for an unexpanded 1–4 tile `CardMediaGrid`.
pub const DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT: f32 = 320.0;

/// Bounding box (`120.0`px) used for unexpanded sibling thumbnails when another tile in the same
/// `CardMediaGrid` is expanded inline.
pub const EXPANDED_GRID_SIBLING_THUMB_BOX: f32 = 120.0;

/// Vertical spacing (`8.0`px) between stacked media slots when a `UniversalCard` has `>= 2` attachments.
pub const MULTI_MEDIA_ITEM_GAP: f32 = 8.0;

/// Horizontal indentation (`20.0`px) reserved to the left of an inline nested reply card for its
/// vertical connector rail.
pub const NESTED_CARD_RAIL_INDENT: f32 = 20.0;

/// Alias for [`NESTED_CARD_RAIL_INDENT`] (`20.0`px) — horizontal indentation reserved by
/// `universal_card_nested_rail` / `show_nested_card_rail`.
pub const NESTED_CARD_RAIL_INDENT_PX: f32 = NESTED_CARD_RAIL_INDENT;

/// Default horizontal overhead (`48.0`px = `28.0`px default card horizontal padding `14 + 14`
/// plus `20.0`px [`NESTED_CARD_RAIL_INDENT_PX`]) between a parent `UniversalCard`'s outer width
/// and a nested child `UniversalCard`'s outer width.
pub const NESTED_CARD_RAIL_OVERHEAD_PX: f32 = 28.0 + NESTED_CARD_RAIL_INDENT_PX;

/// Minimum nested child available width floor (`140.0`px) so deeply nested cards remain readable.
pub const MIN_NESTED_CARD_WIDTH_PX: f32 = 140.0;

/// Stroke thickness (`2.0`px) of the vertical connector rail drawn beside an inline nested reply card.
pub const NESTED_CARD_RAIL_WIDTH: f32 = 2.0;

/// Toolkit-free 2D floating-point size (`width × height`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Size2D {
    pub width: f32,
    pub height: f32,
}

impl Size2D {
    pub const ZERO: Self = Self {
        width: 0.0,
        height: 0.0,
    };

    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// Toolkit-free four-edge padding (`top`, `right`, `bottom`, `left`) for [`UniversalCardSpec`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct CardPadding {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl CardPadding {
    pub const fn new(top: f32, right: f32, bottom: f32, left: f32) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }
}

impl From<f32> for CardPadding {
    fn from(p: f32) -> Self {
        Self {
            top: p,
            right: p,
            bottom: p,
            left: p,
        }
    }
}

impl From<u16> for CardPadding {
    fn from(p: u16) -> Self {
        Self::from(f32::from(p))
    }
}

impl From<[f32; 2]> for CardPadding {
    fn from([v, h]: [f32; 2]) -> Self {
        Self {
            top: v,
            right: h,
            bottom: v,
            left: h,
        }
    }
}

impl From<[u16; 2]> for CardPadding {
    fn from([v, h]: [u16; 2]) -> Self {
        Self::from([f32::from(v), f32::from(h)])
    }
}

impl From<[f32; 4]> for CardPadding {
    fn from([top, right, bottom, left]: [f32; 4]) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }
}

/// Semantic color tone for declarative [`CardBadgeSpec`] and [`CardActionSpec`] controls.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CardActionTone {
    #[default]
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

/// Declarative read-only badge rendered inside a `UniversalCard` header or metadata strip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardBadgeSpec {
    pub icon: Option<crate::IconId>,
    pub label: String,
    pub tone: CardActionTone,
}

impl CardBadgeSpec {
    pub fn new(label: impl Into<String>, tone: CardActionTone) -> Self {
        Self {
            icon: None,
            label: label.into(),
            tone,
        }
    }

    pub fn with_icon(
        icon: crate::IconId,
        label: impl Into<String>,
        tone: CardActionTone,
    ) -> Self {
        Self {
            icon: Some(icon),
            label: label.into(),
            tone,
        }
    }
}

/// Declarative action pill/button rendered in a `UniversalCard` footer strip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardActionSpec<M> {
    pub icon: Option<crate::IconId>,
    pub label: String,
    pub tone: CardActionTone,
    pub active: bool,
    pub tooltip: Option<String>,
    pub on_press: Option<M>,
}

impl<M> CardActionSpec<M> {
    pub fn button(icon: Option<crate::IconId>, label: impl Into<String>, on_press: M) -> Self {
        Self {
            icon,
            label: label.into(),
            tone: CardActionTone::Neutral,
            active: false,
            tooltip: None,
            on_press: Some(on_press),
        }
    }

    pub fn tone(mut self, tone: CardActionTone) -> Self {
        self.tone = tone;
        self
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }
}

/// Outer horizontal sizing result returned by [`compute_universal_card_geometry`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CardOuterWidth {
    Fill,
    Fixed(f32),
}

/// Computed overflow state and visible/total heights for a collapsible card body container.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CollapsibleMetrics {
    pub overflows: bool,
    pub visible_body_height: f32,
    pub total_widget_height: f32,
}

impl CollapsibleMetrics {
    pub fn compute(
        full_content_height: f32,
        button_height: f32,
        max_height: f32,
        spacing: f32,
        is_expanded: bool,
    ) -> Self {
        let (overflows, visible_body_height, total_widget_height) = compute_collapsible_metrics(
            full_content_height,
            button_height,
            max_height,
            spacing,
            is_expanded,
        );
        Self {
            overflows,
            visible_body_height,
            total_widget_height,
        }
    }
}

/// Computes `(overflows, visible_content_height, total_container_height)` for a collapsible body.
pub fn compute_collapsible_metrics(
    full_content_height: f32,
    button_height: f32,
    max_height: f32,
    spacing: f32,
    is_expanded: bool,
) -> (bool, f32, f32) {
    let overflows =
        max_height.is_finite() && max_height > 0.0 && full_content_height > max_height + 0.5;
    if !overflows {
        (false, full_content_height, full_content_height)
    } else {
        let visible_h = if is_expanded {
            full_content_height
        } else {
            full_content_height.min(max_height)
        };
        let total_h = visible_h + spacing.max(0.0) + button_height;
        (true, visible_h, total_h)
    }
}

/// Computes the exact fitted `(width, height)` for an image of `(intrinsic_w, intrinsic_h)`
/// constrained within `max_w` and optional `max_h` without upscaling beyond `1.0x`.
pub fn compute_aspect_fitted_size_2d(
    intrinsic_w: u32,
    intrinsic_h: u32,
    max_w: f32,
    max_h: Option<f32>,
) -> Size2D {
    let (nat_w, nat_h) = if intrinsic_w > 0 && intrinsic_h > 0 {
        (intrinsic_w as f32, intrinsic_h as f32)
    } else {
        (100.0, 100.0)
    };
    let eff_max_w = max_w.max(1.0);
    let scale_w = eff_max_w / nat_w;
    let scale = match max_h {
        Some(mh) => scale_w.min(mh.max(1.0) / nat_h),
        None => scale_w,
    }
    .clamp(0.0, 1.0);

    Size2D::new(
        (nat_w * scale).round().max(1.0),
        (nat_h * scale).round().max(1.0),
    )
}

/// Clamps a frontend display scale factor (`os_scale * ui_scale` or `pixels_per_point`) to
/// a safe finite range (`0.25..=8.0`, defaulting to `1.0`).
pub fn clamp_display_scale_factor(scale_factor: f32) -> f32 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor.clamp(0.25, 8.0)
    } else {
        1.0
    }
}

/// Returns `true` when a static thumbnail's natural source dimensions exceed 2× its rendered
/// physical pixel dimensions (where single-level GPU bilinear filtering aliases badly and
/// `ImageScalingMode::TiledCpu` should downsample via `Lanczos3`).
pub fn is_oversized_static_thumbnail(
    src_w: u32,
    src_h: u32,
    disp_w: f32,
    disp_h: f32,
    scale_factor: f32,
) -> bool {
    let sf = clamp_display_scale_factor(scale_factor);
    let phys_w = (disp_w * sf).max(1.0);
    let phys_h = (disp_h * sf).max(1.0);
    (src_w as f32) > phys_w * 2.0 || (src_h as f32) > phys_h * 2.0
}

/// Computes pixel `(width, height)` for a card thumbnail scaled so its longer side equals `max_box`
/// (preserving aspect ratio with shorter side clamped to `>= 35.0`px), falling back from
/// `(tn_w, tn_h)` to `(orig_w, orig_h)` to `(125, 125)`.
pub fn compute_thumbnail_pixel_dims(
    tn_w: Option<u32>,
    tn_h: Option<u32>,
    orig_w: Option<u32>,
    orig_h: Option<u32>,
    max_box: f32,
) -> (f32, f32) {
    let eff_box = max_box.max(35.0);
    let (w, h) = match (tn_w, tn_h, orig_w, orig_h) {
        (Some(tw), Some(th), _, _) if tw > 0 && th > 0 => (tw as f32, th as f32),
        (_, _, Some(ow), Some(oh)) if ow > 0 && oh > 0 => (ow as f32, oh as f32),
        _ => (125.0, 125.0),
    };
    if w >= h {
        let scale = eff_box / w;
        (eff_box.round(), (h * scale).round().max(35.0))
    } else {
        let scale = eff_box / h;
        ((w * scale).round().max(35.0), eff_box.round())
    }
}

/// Computes fitted `(width, height)` for an inline-expanded card image within `(avail_w, avail_h)`
/// without upscaling beyond `1.0x`.
pub fn compute_fitted_expanded_image_dims(
    orig_w: u32,
    orig_h: u32,
    avail_w: f32,
    avail_h: f32,
) -> (f32, f32) {
    let wf = (orig_w.max(1)) as f32;
    let hf = (orig_h.max(1)) as f32;
    let max_w = avail_w.max(120.0);
    let max_h = avail_h.max(120.0);
    let scale = (max_w / wf).min(max_h / hf).clamp(0.0, 1.0);
    ((wf * scale).round().max(1.0), (hf * scale).round().max(1.0))
}

/// Effective minimum horizontal width required to keep card body text side-by-side next to an
/// inline-expanded image, scaling upward when `font_scale > 1.0` and never shrinking below `300.0`px.
pub fn min_side_by_side_text_width(font_scale: f32) -> f32 {
    MIN_SIDE_BY_SIDE_TEXT_WIDTH * font_scale.clamp(0.5, 3.0).max(1.0)
}

/// Returns `true` when an image of natural dimensions `(orig_w, orig_h)` exceeds `(avail_w, avail_h)`
/// and therefore downscales in `Fit` mode (eligible for `Fit ↔ 1:1` full-resolution zoom).
pub fn is_expanded_image_oversized(
    orig_w: u32,
    orig_h: u32,
    avail_w: f32,
    avail_h: f32,
) -> bool {
    let (fw, fh) = compute_fitted_expanded_image_dims(orig_w, orig_h, avail_w, avail_h);
    (orig_w as f32) > fw + 0.5 || (orig_h as f32) > fh + 0.5
}

/// Returns `true` when an inline-expanded image of width `expanded_w` should stack vertically above
/// the card's text column rather than squeezing side-by-side text below readable minimum width.
pub fn should_push_down_expanded_media(
    avail_content_w: f32,
    expanded_w: f32,
    col_gap: f32,
    font_scale: f32,
    extra_min_text_w: f32,
) -> bool {
    let min_text_w = min_side_by_side_text_width(font_scale).max(extra_min_text_w);
    avail_content_w - expanded_w - col_gap < min_text_w
}

/// Reconciles actual decoded GPU texture dimensions (`tex_size`) with optional known full-image
/// metadata (`natural_size`) and temporary thumbnail-placeholder status (`is_thumbnail_fallback`).
pub fn resolve_effective_intrinsic_dims(
    tex_size: Option<(u32, u32)>,
    natural_size: Option<(u32, u32)>,
    is_thumbnail_fallback: bool,
) -> (u32, u32) {
    match tex_size {
        Some((tw, th)) if tw > 1 || th > 1 => {
            let tex_w = tw.max(1);
            let tex_h = th.max(1);
            let tex_ar = (tex_w as f32) / (tex_h as f32);
            if let Some((ow, oh)) = natural_size.filter(|&(w, h)| w > 0 && h > 0) {
                let orig_ar = (ow as f32) / (oh as f32);
                let rel_ar_diff = (orig_ar - tex_ar).abs() / tex_ar.max(0.001);
                if is_thumbnail_fallback && rel_ar_diff > 0.10 {
                    (tex_w, tex_h)
                } else if rel_ar_diff <= 0.05 {
                    (ow, oh)
                } else {
                    let adjusted_h = ((ow as f32) / tex_ar).round().max(1.0) as u32;
                    (ow, adjusted_h)
                }
            } else {
                (tex_w, tex_h)
            }
        }
        _ => natural_size
            .filter(|&(w, h)| w > 0 && h > 0)
            .unwrap_or((100, 100)),
    }
}

/// Optional UI-toolkit paragraph shaper hook used by [`compute_universal_card_width`] and
/// [`compute_universal_card_geometry`] when exact font shaping is available.
pub trait TextMeasurer {
    fn measure_text(&self, text: &str, font_size: f32, max_width: f32) -> Size2D;
}

fn measure_or_estimate_text(
    text_str: &str,
    font_size: f32,
    max_width: f32,
    char_width_factor: f32,
    measurer: Option<&dyn TextMeasurer>,
) -> Size2D {
    if let Some(m) = measurer {
        return m.measure_text(text_str, font_size, max_width);
    }
    let line_h = font_size * 1.3;
    if text_str.is_empty() {
        return Size2D::new(0.0, line_h);
    }
    let glyph_w = (font_size * char_width_factor).max(1.0);
    if !max_width.is_finite() {
        let mut max_line_chars = 0usize;
        let mut lines = 0usize;
        for line in text_str.split('\n') {
            max_line_chars = max_line_chars.max(line.chars().count());
            lines += 1;
        }
        return Size2D::new(
            (max_line_chars as f32) * glyph_w,
            (lines.max(1) as f32) * line_h,
        );
    }

    let eff_max = max_width.max(1.0);
    let approx_chars_per_line = (eff_max / glyph_w).max(12.0) as usize;
    let mut max_line_w = 0.0f32;
    let mut total_lines = 0usize;
    for line in text_str.split('\n') {
        let char_count = line.chars().count();
        if char_count == 0 {
            total_lines += 1;
        } else {
            let line_raw_w = (char_count as f32) * glyph_w;
            max_line_w = max_line_w.max(line_raw_w.min(eff_max));
            total_lines += char_count.div_ceil(approx_chars_per_line);
        }
    }
    Size2D::new(max_line_w, (total_lines.max(1) as f32) * line_h)
}

/// Declarative measurement descriptor for a single pill, badge, metadata label, or action button
/// inside a `UniversalCard` header row.
#[derive(Debug, Clone)]
pub struct HeaderItemSpec<'a> {
    pub label: Cow<'a, str>,
    pub font_size: f32,
    pub horizontal_padding: f32,
}

/// Media type of an individual tile inside a `CardMediaGrid`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardMediaTileKind {
    #[default]
    Image,
    Gif,
    Video,
}

impl CardMediaTileKind {
    pub const fn default_badge_label(self) -> Option<&'static str> {
        match self {
            Self::Image => None,
            Self::Gif => Some("▶ GIF"),
            Self::Video => Some("▶ VIDEO"),
        }
    }
}

/// Per-tile geometry and state descriptor inside [`CardMediaGridSpec`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CardMediaTileSpec {
    pub kind: CardMediaTileKind,
    pub thumb_dims: Option<(u32, u32)>,
    pub natural_dims: Option<(u32, u32)>,
    pub expansion_mode: MediaExpansionMode,
    pub full_ready: bool,
    pub sensitive_blurred: bool,
}

impl CardMediaTileSpec {
    pub fn is_effectively_expanded(&self) -> bool {
        !self.sensitive_blurred
            && !matches!(self.kind, CardMediaTileKind::Video)
            && self.expansion_mode.is_expanded()
    }
}

/// Fixed-capacity (`1..=4` tile) declarative geometry descriptor for a `CardMediaGrid`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardMediaGridSpec {
    pub tiles: [CardMediaTileSpec; MAX_CARD_MEDIA_GRID_TILES],
    pub tile_count: u8,
    pub gap: f32,
    pub max_grid_height: f32,
    pub max_expanded_height: f32,
    pub scrollbar_allowance: f32,
    pub after_body: bool,
}

impl Default for CardMediaGridSpec {
    fn default() -> Self {
        Self {
            tiles: [CardMediaTileSpec::default(); MAX_CARD_MEDIA_GRID_TILES],
            tile_count: 0,
            gap: CARD_MEDIA_GRID_GAP,
            max_grid_height: DEFAULT_CARD_MEDIA_GRID_MAX_HEIGHT,
            max_expanded_height: 560.0,
            scrollbar_allowance: HORIZONTAL_MEDIA_SCROLLBAR_ALLOWANCE,
            after_body: false,
        }
    }
}

impl CardMediaGridSpec {
    pub fn from_slice(slice: &[CardMediaTileSpec]) -> Self {
        let mut out = Self::default();
        let count = slice.len().min(MAX_CARD_MEDIA_GRID_TILES);
        out.tile_count = count as u8;
        out.tiles[..count].copy_from_slice(&slice[..count]);
        out
    }

    pub fn active_tiles(&self) -> &[CardMediaTileSpec] {
        let n = (self.tile_count as usize).min(MAX_CARD_MEDIA_GRID_TILES);
        &self.tiles[..n]
    }

    pub const fn with_gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    pub const fn with_max_grid_height(mut self, max_grid_height: f32) -> Self {
        self.max_grid_height = max_grid_height;
        self
    }

    pub const fn with_max_expanded_height(mut self, max_expanded_height: f32) -> Self {
        self.max_expanded_height = max_expanded_height;
        self
    }

    pub const fn with_scrollbar_allowance(mut self, scrollbar_allowance: f32) -> Self {
        self.scrollbar_allowance = scrollbar_allowance;
        self
    }

    pub const fn with_after_body(mut self, after_body: bool) -> Self {
        self.after_body = after_body;
        self
    }
}

/// Computed slot bounds and expansion flags for one tile in a [`CardMediaGridLayout`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CardMediaTileLayout {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub is_expanded_slot: bool,
    pub is_full_resolution_slot: bool,
    pub needs_horizontal_scroll: bool,
}

/// Deterministic layout of `1`, `1×2`, `1+2`, or `2×2` media tiles (or vertically stacked per-tile
/// inline `Fit` / `FullResolution` expansions) shared across all browser shell frontends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardMediaGridLayout {
    pub tiles: [CardMediaTileLayout; MAX_CARD_MEDIA_GRID_TILES],
    pub tile_count: u8,
    pub total_width: f32,
    pub total_height: f32,
    pub any_expanded: bool,
}

impl Default for CardMediaGridLayout {
    fn default() -> Self {
        Self {
            tiles: [CardMediaTileLayout::default(); MAX_CARD_MEDIA_GRID_TILES],
            tile_count: 0,
            total_width: 0.0,
            total_height: 0.0,
            any_expanded: false,
        }
    }
}

impl CardMediaGridLayout {
    pub fn active_tiles(&self) -> &[CardMediaTileLayout] {
        let n = (self.tile_count as usize).min(MAX_CARD_MEDIA_GRID_TILES);
        &self.tiles[..n]
    }
}

/// Computes normalized `(u_min, v_min, u_max, v_max)` centered UV crop coordinates in `0.0..=1.0`
/// so a source image `(src_w, src_h)` fills `(tile_w, tile_h)` without stretching (`Cover` fit).
pub fn compute_cover_uv_bounds(
    src_w: u32,
    src_h: u32,
    tile_w: f32,
    tile_h: f32,
) -> (f32, f32, f32, f32) {
    let sw = (src_w.max(1)) as f32;
    let sh = (src_h.max(1)) as f32;
    let tw = tile_w.max(1.0);
    let th = tile_h.max(1.0);
    let src_ar = sw / sh;
    let tile_ar = tw / th;
    if (src_ar - tile_ar).abs() <= 1e-4 {
        (0.0, 0.0, 1.0, 1.0)
    } else if src_ar > tile_ar {
        let u_span = (tile_ar / src_ar).clamp(0.01, 1.0);
        let u0 = (1.0 - u_span) * 0.5;
        (u0, 0.0, 1.0 - u0, 1.0)
    } else {
        let v_span = (src_ar / tile_ar).clamp(0.01, 1.0);
        let v0 = (1.0 - v_span) * 0.5;
        (0.0, v0, 1.0, 1.0 - v0)
    }
}

/// Computes exact tile positions, dimensions, and total bounding size for `spec` inside `avail_w`.
pub fn compute_card_media_grid_layout(
    spec: &CardMediaGridSpec,
    avail_w: f32,
) -> CardMediaGridLayout {
    let active = spec.active_tiles();
    let count = active.len();
    if count == 0 {
        return CardMediaGridLayout::default();
    }

    let eff_w = avail_w.max(120.0);
    let gap = spec.gap.max(0.0).round();
    let max_grid_h = spec.max_grid_height.max(90.0).round();
    let max_exp_h = spec.max_expanded_height.max(120.0);
    let any_expanded = active.iter().any(CardMediaTileSpec::is_effectively_expanded);

    let mut out = CardMediaGridLayout {
        tiles: [CardMediaTileLayout::default(); MAX_CARD_MEDIA_GRID_TILES],
        tile_count: count as u8,
        total_width: 0.0,
        total_height: 0.0,
        any_expanded,
    };

    if any_expanded {
        let mut cur_y = 0.0f32;
        let mut max_w = 0.0f32;
        for (i, tile) in active.iter().enumerate() {
            let layout_slot = if tile.is_effectively_expanded() {
                let (ow, oh) = tile
                    .natural_dims
                    .filter(|&(w, h)| w > 0 && h > 0)
                    .or_else(|| tile.thumb_dims.filter(|&(w, h)| w > 0 && h > 0))
                    .unwrap_or((320, 240));
                let is_full_res = matches!(tile.kind, CardMediaTileKind::Image)
                    && tile.full_ready
                    && tile.expansion_mode.is_full_resolution();
                if is_full_res {
                    let nat_w = (ow.max(1)) as f32;
                    let nat_h = (oh.max(1)) as f32;
                    if nat_w > eff_w + 0.5 {
                        CardMediaTileLayout {
                            x: 0.0,
                            y: cur_y,
                            width: eff_w,
                            height: nat_h + spec.scrollbar_allowance.max(0.0),
                            is_expanded_slot: true,
                            is_full_resolution_slot: true,
                            needs_horizontal_scroll: true,
                        }
                    } else {
                        CardMediaTileLayout {
                            x: 0.0,
                            y: cur_y,
                            width: nat_w,
                            height: nat_h,
                            is_expanded_slot: true,
                            is_full_resolution_slot: true,
                            needs_horizontal_scroll: false,
                        }
                    }
                } else {
                    let (ew, eh) = compute_fitted_expanded_image_dims(ow, oh, eff_w, max_exp_h);
                    CardMediaTileLayout {
                        x: 0.0,
                        y: cur_y,
                        width: ew,
                        height: eh,
                        is_expanded_slot: true,
                        is_full_resolution_slot: false,
                        needs_horizontal_scroll: false,
                    }
                }
            } else {
                let (tw, th) = compute_thumbnail_pixel_dims(
                    tile.thumb_dims.map(|d| d.0),
                    tile.thumb_dims.map(|d| d.1),
                    tile.natural_dims.map(|d| d.0),
                    tile.natural_dims.map(|d| d.1),
                    EXPANDED_GRID_SIBLING_THUMB_BOX,
                );
                CardMediaTileLayout {
                    x: 0.0,
                    y: cur_y,
                    width: tw,
                    height: th,
                    is_expanded_slot: false,
                    is_full_resolution_slot: false,
                    needs_horizontal_scroll: false,
                }
            };
            max_w = max_w.max(layout_slot.width);
            cur_y += layout_slot.height;
            if i + 1 < count {
                cur_y += gap;
            }
            out.tiles[i] = layout_slot;
        }
        out.total_width = max_w;
        out.total_height = cur_y;
        return out;
    }

    match count {
        1 => {
            let t0 = &active[0];
            let (w, h) = t0
                .thumb_dims
                .filter(|&(w, h)| w > 0 && h > 0)
                .or_else(|| t0.natural_dims.filter(|&(w, h)| w > 0 && h > 0))
                .unwrap_or((320, 200));
            let sz = compute_aspect_fitted_size_2d(w, h, eff_w, Some(max_grid_h));
            out.tiles[0] = CardMediaTileLayout {
                x: 0.0,
                y: 0.0,
                width: sz.width,
                height: sz.height,
                ..Default::default()
            };
            out.total_width = sz.width;
            out.total_height = sz.height;
        }
        2 => {
            let col_w = ((eff_w - gap).max(80.0) * 0.5).floor();
            let row_h = (col_w * 0.75).round().clamp(80.0, max_grid_h);
            out.tiles[0] = CardMediaTileLayout {
                x: 0.0,
                y: 0.0,
                width: col_w,
                height: row_h,
                ..Default::default()
            };
            out.tiles[1] = CardMediaTileLayout {
                x: col_w + gap,
                y: 0.0,
                width: col_w,
                height: row_h,
                ..Default::default()
            };
            out.total_width = 2.0 * col_w + gap;
            out.total_height = row_h;
        }
        3 => {
            let col_w = ((eff_w - gap).max(80.0) * 0.5).floor();
            let target_h = max_grid_h.min((col_w * 1.15).round()).max(120.0 + gap);
            let right_h = ((target_h - gap) * 0.5).floor().max(60.0);
            let left_h = 2.0 * right_h + gap;
            out.tiles[0] = CardMediaTileLayout {
                x: 0.0,
                y: 0.0,
                width: col_w,
                height: left_h,
                ..Default::default()
            };
            out.tiles[1] = CardMediaTileLayout {
                x: col_w + gap,
                y: 0.0,
                width: col_w,
                height: right_h,
                ..Default::default()
            };
            out.tiles[2] = CardMediaTileLayout {
                x: col_w + gap,
                y: right_h + gap,
                width: col_w,
                height: right_h,
                ..Default::default()
            };
            out.total_width = 2.0 * col_w + gap;
            out.total_height = left_h;
        }
        _ => {
            let col_w = ((eff_w - gap).max(80.0) * 0.5).floor();
            let row_h = ((max_grid_h - gap).max(120.0) * 0.5)
                .floor()
                .min((col_w * 0.75).round())
                .max(60.0);
            out.tiles[0] = CardMediaTileLayout {
                x: 0.0,
                y: 0.0,
                width: col_w,
                height: row_h,
                ..Default::default()
            };
            out.tiles[1] = CardMediaTileLayout {
                x: col_w + gap,
                y: 0.0,
                width: col_w,
                height: row_h,
                ..Default::default()
            };
            out.tiles[2] = CardMediaTileLayout {
                x: 0.0,
                y: row_h + gap,
                width: col_w,
                height: row_h,
                ..Default::default()
            };
            out.tiles[3] = CardMediaTileLayout {
                x: col_w + gap,
                y: row_h + gap,
                width: col_w,
                height: row_h,
                ..Default::default()
            };
            out.total_width = 2.0 * col_w + gap;
            out.total_height = 2.0 * row_h + gap;
        }
    }
    out
}

/// Declarative media geometry descriptor for [`UniversalCardSpec`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum CardMediaSpec {
    #[default]
    None,
    Fixed {
        width: f32,
        height: f32,
    },
    Thumbnail {
        tn_w: Option<u32>,
        tn_h: Option<u32>,
        orig_w: Option<u32>,
        orig_h: Option<u32>,
        max_box: f32,
        extra_height: f32,
    },
    ExpandedImage {
        orig_w: u32,
        orig_h: u32,
        max_expanded_height: f32,
    },
    FullResImage {
        orig_w: u32,
        orig_h: u32,
        scrollbar_allowance: f32,
    },
    Grid(CardMediaGridSpec),
}

/// Declarative specification for a compact single-row collapsed filter stub rendered by
/// `UniversalCard` (`Filtered … — activate to expand`, paired with [`crate::IconId::VolumeXmark`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollapsedCardStubSpec<'a> {
    pub subject: Cow<'a, str>,
    pub reason: Option<Cow<'a, str>>,
}

impl<'a> CollapsedCardStubSpec<'a> {
    pub fn new(subject: impl Into<Cow<'a, str>>, reason: Option<Cow<'a, str>>) -> Self {
        Self {
            subject: subject.into(),
            reason,
        }
    }

    /// Formats the canonical muted stub summary string (`"Filtered <subject> (<reason>) — activate to expand"`).
    /// Frontends pair this label with [`crate::IconId::VolumeXmark`].
    pub fn format_label(&self) -> String {
        let subj = self.subject.trim();
        if let Some(r) = self.reason.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            format!("Filtered {subj} ({r}) — activate to expand")
        } else {
            format!("Filtered {subj} — activate to expand")
        }
    }

    /// Projects this collapsed stub specification onto its compact single-row [`UniversalCardSpec`].
    pub fn to_card_spec(
        &self,
        font_scale: f32,
        base_padding: CardPadding,
        is_matched: bool,
    ) -> UniversalCardSpec<'static> {
        UniversalCardSpec::from_collapsed_stub(self, font_scale, base_padding, is_matched)
    }
}

/// Declarative wrapped-pill row descriptor (e.g. reply backlinks or tag chips) for [`UniversalCardSpec`].
#[derive(Debug, Clone)]
pub struct WrappedPillsSpec<'a> {
    pub prefix_label: Option<Cow<'a, str>>,
    pub sample_label: Cow<'a, str>,
    pub pill_count: usize,
    pub font_size: f32,
    pub pill_horizontal_padding: f32,
}

/// Declarative geometry specification paired with `UniversalCard` so callers across any UI
/// frontend or headless test harness share identical [`CardWidthMode`] natural `Tight` width
/// sizing and zero-drift virtualization height estimation.
#[derive(Debug, Clone)]
pub struct UniversalCardSpec<'a> {
    pub font_scale: f32,
    pub is_compact: bool,
    pub padding: CardPadding,
    pub header_items: Vec<HeaderItemSpec<'a>>,
    pub right_header_items: Vec<HeaderItemSpec<'a>>,
    pub is_matched: bool,
    pub sub_header_texts: Vec<Cow<'a, str>>,
    /// Optional trailing inline control width (e.g. a save-media icon button) reserved on each
    /// non-empty `sub_header_texts` row when sizing `Tight` cards and estimating wrapped height.
    pub sub_header_trailing_width: f32,
    pub extra_header_height: f32,
    pub media_items: Vec<CardMediaSpec>,
    pub heading_text: Option<Cow<'a, str>>,
    pub wrapped_pills: Option<WrappedPillsSpec<'a>>,
    pub body_text: Option<Cow<'a, str>>,
    pub body_max_collapsed_height: Option<f32>,
    pub is_body_expanded: bool,
    pub footer_min_width: f32,
    pub footer_height: f32,
    pub extra_children_height: f32,
    pub min_inner_width: f32,
}

impl<'a> Default for UniversalCardSpec<'a> {
    fn default() -> Self {
        Self {
            font_scale: 1.0,
            is_compact: false,
            padding: CardPadding {
                top: 10.0,
                right: 14.0,
                bottom: 10.0,
                left: 14.0,
            },
            header_items: Vec::new(),
            right_header_items: Vec::new(),
            is_matched: false,
            sub_header_texts: Vec::new(),
            sub_header_trailing_width: 0.0,
            extra_header_height: 0.0,
            media_items: Vec::new(),
            heading_text: None,
            wrapped_pills: None,
            body_text: None,
            body_max_collapsed_height: None,
            is_body_expanded: false,
            footer_min_width: 0.0,
            footer_height: 0.0,
            extra_children_height: 0.0,
            min_inner_width: 0.0,
        }
    }
}

impl<'a> UniversalCardSpec<'a> {
    /// Builds a compact single-row [`UniversalCardSpec`] for a [`CollapsedCardStubSpec`].
    pub fn from_collapsed_stub(
        stub: &CollapsedCardStubSpec<'_>,
        font_scale: f32,
        base_padding: CardPadding,
        is_matched: bool,
    ) -> UniversalCardSpec<'static> {
        let scale = font_scale.clamp(0.5, 3.0);
        UniversalCardSpec {
            font_scale: scale,
            is_compact: true,
            padding: CardPadding {
                top: 6.0,
                right: base_padding.right,
                bottom: 6.0,
                left: base_padding.left,
            },
            header_items: vec![HeaderItemSpec {
                label: Cow::Owned(stub.format_label()),
                font_size: (12.0 * scale).round(),
                // Account for leading `IconId::VolumeXmark` SVG (`(12.0 * scale).round()`) + 5px gap.
                horizontal_padding: (12.0 * scale).round() + 5.0 + 8.0,
            }],
            right_header_items: vec![HeaderItemSpec {
                label: Cow::Borrowed(DEFAULT_COLLAPSED_STUB_EXPAND_LABEL),
                font_size: (11.0 * scale).round(),
                horizontal_padding: 12.0,
            }],
            is_matched,
            min_inner_width: 240.0,
            ..UniversalCardSpec::default()
        }
    }

    /// Converts a single [`CardMediaSpec`] into a `0..=1`-item `Vec<CardMediaSpec>`
    /// (returning an empty `Vec` for [`CardMediaSpec::None`]).
    pub fn media_items_from_single(media: CardMediaSpec) -> Vec<CardMediaSpec> {
        if matches!(media, CardMediaSpec::None) {
            Vec::new()
        } else {
            vec![media]
        }
    }

    /// Replaces the card's media specification with a single [`CardMediaSpec`].
    pub fn with_media(mut self, media: CardMediaSpec) -> Self {
        self.set_media(media);
        self
    }

    /// Mutably sets the card's media specification to a single [`CardMediaSpec`].
    pub fn set_media(&mut self, media: CardMediaSpec) {
        self.media_items = Self::media_items_from_single(media);
    }

    /// Returns `true` when any media item on this card is expanded beyond `Thumbnail` mode
    /// (`ExpandedImage`, `FullResImage`, or a `Grid` with any expanded tile).
    pub fn has_expanded_media(&self) -> bool {
        self.media_items.iter().any(|m| match m {
            CardMediaSpec::ExpandedImage { .. } | CardMediaSpec::FullResImage { .. } => true,
            CardMediaSpec::Grid(g) => g
                .active_tiles()
                .iter()
                .any(CardMediaTileSpec::is_effectively_expanded),
            CardMediaSpec::None
            | CardMediaSpec::Fixed { .. }
            | CardMediaSpec::Thumbnail { .. } => false,
        })
    }

    /// Returns the primary (first active) [`CardMediaSpec`] on this card, or [`CardMediaSpec::None`].
    pub fn primary_media(&self) -> CardMediaSpec {
        self.media_items
            .iter()
            .copied()
            .find(|m| !matches!(m, CardMediaSpec::None))
            .unwrap_or(CardMediaSpec::None)
    }

    /// Replaces the card's media specification with `0..N` [`CardMediaSpec`] items.
    pub fn with_media_items(mut self, items: Vec<CardMediaSpec>) -> Self {
        self.media_items = items;
        self
    }

    /// Returns the number of active (non-`None`) media entries on this card specification.
    pub fn active_media_count(&self) -> usize {
        self.media_items
            .iter()
            .filter(|m| !matches!(m, CardMediaSpec::None))
            .count()
    }

    /// Resolves `(has_media, media_zone_width, media_zone_height, should_push_down)` across `0..N`
    /// media items, preserving bit-identical `0`/`1`-item metrics and vertically stacking `>= 2`
    /// items separated by [`MULTI_MEDIA_ITEM_GAP`].
    pub fn resolve_media_zone_dims(
        &self,
        max_inner_w: f32,
        col_gap: f32,
        font_scale: f32,
        min_inner_w: f32,
    ) -> (bool, f32, f32, bool) {
        let mut active_count = 0usize;
        let mut first_active = CardMediaSpec::None;
        for &m in &self.media_items {
            if !matches!(m, CardMediaSpec::None) {
                if active_count == 0 {
                    first_active = m;
                }
                active_count += 1;
            }
        }
        if active_count == 0 {
            return (false, 0.0, 0.0, false);
        }
        if active_count == 1 {
            return resolve_media_dims(first_active, max_inner_w, col_gap, font_scale, min_inner_w);
        }
        let mut max_w = 0.0_f32;
        let mut total_h = 0.0_f32;
        let mut any_push_down = false;
        let mut seen = 0usize;
        for &m in &self.media_items {
            let (has, w, h, pd) =
                resolve_media_dims(m, max_inner_w, col_gap, font_scale, min_inner_w);
            if has {
                if seen > 0 {
                    total_h += MULTI_MEDIA_ITEM_GAP;
                }
                max_w = max_w.max(w);
                total_h += h;
                any_push_down |= pd;
                seen += 1;
            }
        }
        (seen > 0, max_w, total_h, any_push_down)
    }
}

fn resolve_media_dims(
    media: CardMediaSpec,
    max_inner_w: f32,
    col_gap: f32,
    font_scale: f32,
    min_inner_w: f32,
) -> (bool, f32, f32, bool) {
    match media {
        CardMediaSpec::None => (false, 0.0, 0.0, false),
        CardMediaSpec::Fixed { width, height } => {
            (true, width.max(0.0), height.max(0.0), false)
        }
        CardMediaSpec::Thumbnail {
            tn_w,
            tn_h,
            orig_w,
            orig_h,
            max_box,
            extra_height,
        } => {
            let (tw, th) = compute_thumbnail_pixel_dims(tn_w, tn_h, orig_w, orig_h, max_box);
            (true, tw, th + extra_height.max(0.0), false)
        }
        CardMediaSpec::ExpandedImage {
            orig_w,
            orig_h,
            max_expanded_height,
        } => {
            let (ew, eh) =
                compute_fitted_expanded_image_dims(orig_w, orig_h, max_inner_w, max_expanded_height);
            let push_down = should_push_down_expanded_media(
                max_inner_w,
                ew,
                col_gap,
                font_scale,
                min_inner_w,
            );
            (true, ew, eh, push_down)
        }
        CardMediaSpec::FullResImage {
            orig_w,
            orig_h,
            scrollbar_allowance,
        } => {
            let nat_w = (orig_w.max(1)) as f32;
            let nat_h = (orig_h.max(1)) as f32;
            if nat_w > max_inner_w + 0.5 {
                (
                    true,
                    max_inner_w,
                    nat_h + scrollbar_allowance.max(0.0),
                    true,
                )
            } else {
                let push_down = should_push_down_expanded_media(
                    max_inner_w,
                    nat_w,
                    col_gap,
                    font_scale,
                    min_inner_w,
                );
                (true, nat_w, nat_h, push_down)
            }
        }
        CardMediaSpec::Grid(grid) => {
            if grid.tile_count == 0 {
                (false, 0.0, 0.0, false)
            } else {
                let layout = compute_card_media_grid_layout(&grid, max_inner_w);
                (true, layout.total_width, layout.total_height, true)
            }
        }
    }
}

/// Computes the natural outer pixel width for a `UniversalCard` under [`CardWidthMode::Tight`],
/// using `measurer` when provided and deterministic character-width math otherwise.
pub fn compute_universal_card_width(
    spec: &UniversalCardSpec<'_>,
    avail_stream_w: f32,
    max_card_width: f32,
    measurer: Option<&dyn TextMeasurer>,
) -> f32 {
    compute_universal_card_width_with_spacing(spec, avail_stream_w, max_card_width, 8.0, measurer)
}

/// Computes the natural outer pixel width for a `UniversalCard` under [`CardWidthMode::Tight`]
/// with an explicit horizontal `header_item_spacing` between adjacent header widgets.
pub fn compute_universal_card_width_with_spacing(
    spec: &UniversalCardSpec<'_>,
    avail_stream_w: f32,
    max_card_width: f32,
    header_item_spacing: f32,
    measurer: Option<&dyn TextMeasurer>,
) -> f32 {
    let scale = spec.font_scale.clamp(0.5, 3.0);
    let item_gap = header_item_spacing.max(0.0);
    let s_body = ((if spec.is_compact { 11.0 } else { 13.0 }) * scale).round();
    let s_sub = ((if spec.is_compact { 13.0 } else { 15.0 }) * scale).round();
    let h_pad = (spec.padding.left + spec.padding.right).max(0.0);
    let col_gap = if spec.is_compact { 10.0 } else { 12.0 };

    let eff_cap = if max_card_width > 0.0 {
        avail_stream_w.min(max_card_width.max(220.0))
    } else {
        avail_stream_w
    }
    .max(160.0);
    let max_inner_w = (eff_cap - h_pad).max(120.0);

    // 1. Header single-line natural width
    let mut header_w = 0.0f32;
    let mut header_count = 0usize;
    for item in &spec.header_items {
        let w = measure_or_estimate_text(&item.label, item.font_size, f32::INFINITY, 0.55, measurer)
            .width
            .ceil()
            + item.horizontal_padding;
        header_w += w;
        header_count += 1;
    }
    if spec.is_matched {
        let w = measure_or_estimate_text("MATCH", 10.0, f32::INFINITY, 0.55, measurer)
            .width
            .ceil()
            + 10.0;
        header_w += w;
        header_count += 1;
    }
    if header_count > 1 {
        header_w += ((header_count - 1) as f32) * item_gap;
    }

    let mut right_w = 0.0f32;
    for (i, item) in spec.right_header_items.iter().enumerate() {
        if i > 0 {
            right_w += item_gap;
        }
        right_w += measure_or_estimate_text(
            &item.label,
            item.font_size,
            f32::INFINITY,
            0.55,
            measurer,
        )
        .width
        .ceil()
            + item.horizontal_padding;
    }
    if right_w > 0.0 {
        header_w = if header_w > 0.0 {
            header_w + item_gap + right_w
        } else {
            right_w
        };
    }

    let mut sub_header_max_w = 0.0f32;
    let sub_trailing = spec.sub_header_trailing_width.max(0.0);
    for sub in &spec.sub_header_texts {
        if !sub.is_empty() {
            let sw = measure_or_estimate_text(
                sub,
                11.0 * scale,
                (max_inner_w - sub_trailing).max(40.0),
                0.55,
                measurer,
            )
            .width
            .ceil()
                + 4.0
                + sub_trailing;
            sub_header_max_w = sub_header_max_w.max(sw);
        }
    }

    // 2. Media + right-hand column natural width
    let (has_media, media_w, _, push_down) = spec.resolve_media_zone_dims(
        max_inner_w,
        col_gap,
        scale,
        spec.footer_min_width,
    );
    let max_right_w = if has_media && !push_down {
        (max_inner_w - media_w - col_gap).max(80.0)
    } else {
        max_inner_w
    };

    let mut right_nat_w = spec.footer_min_width.min(max_right_w);
    if let Some(ref heading) = spec.heading_text
        && !heading.is_empty()
    {
        let hw = measure_or_estimate_text(heading, s_sub, max_right_w, 0.55, measurer)
            .width
            .ceil();
        right_nat_w = right_nat_w.max(hw);
    }
    if let Some(ref pills) = spec.wrapped_pills
        && pills.pill_count > 0
    {
        let prefix_w = pills.prefix_label.as_deref().map_or(0.0, |lbl| {
            measure_or_estimate_text(lbl, pills.font_size, max_right_w, 0.55, measurer)
                .width
                .ceil()
                + 6.0
        });
        let single_pill_w = measure_or_estimate_text(
            &pills.sample_label,
            pills.font_size,
            max_right_w,
            0.55,
            measurer,
        )
        .width
        .ceil()
            + pills.pill_horizontal_padding;
        let pills_w = prefix_w
            + (pills.pill_count as f32) * single_pill_w
            + (pills.pill_count.saturating_sub(1) as f32) * 6.0;
        right_nat_w = right_nat_w.max(pills_w.min(max_right_w));
    }
    if let Some(ref body) = spec.body_text
        && !body.is_empty()
    {
        let sz = measure_or_estimate_text(body, s_body, max_right_w, 0.54, measurer);
        right_nat_w = right_nat_w.max((sz.width.ceil() + 6.0).min(max_right_w));
        if let Some(cap_h) = spec.body_max_collapsed_height
            && cap_h.is_finite()
            && cap_h > 0.0
            && sz.height > cap_h + 0.5
        {
            let btn_w = measure_or_estimate_text(
                DEFAULT_COLLAPSIBLE_EXPAND_LABEL,
                (11.0 * scale).round(),
                max_right_w,
                0.55,
                measurer,
            )
            .width
            .ceil()
                + 16.0;
            right_nat_w = right_nat_w.max(btn_w.min(max_right_w));
        }
    }

    let body_zone_w = if has_media {
        if push_down {
            media_w.max(right_nat_w)
        } else if right_nat_w > 0.0 {
            media_w + col_gap + right_nat_w
        } else {
            media_w
        }
    } else {
        right_nat_w
    };

    let min_outer = 220.0_f32.min(eff_cap);
    let stream_cap = avail_stream_w.max(eff_cap).max(min_outer);
    let body_outer = (sub_header_max_w.max(body_zone_w) + h_pad)
        .ceil()
        .clamp(min_outer, eff_cap);
    let header_and_children_outer = ((header_w + 4.0).max(spec.min_inner_width) + h_pad)
        .ceil()
        .clamp(min_outer, stream_cap);
    body_outer.max(header_and_children_outer)
}

/// Computes `(CardOuterWidth, outer_width_px, outer_height_px)` for a `UniversalCard` from its
/// paired [`UniversalCardSpec`], using exact shaped text dimensions when `exact_shaping == true`
/// and `Some(measurer)` is provided, and deterministic character-width math otherwise.
#[allow(clippy::too_many_arguments)]
pub fn compute_universal_card_geometry(
    spec: &UniversalCardSpec<'_>,
    mode: CardWidthMode,
    max_card_width: f32,
    viewport_width: f32,
    _viewport_height: f32,
    horizontal_stream_padding: f32,
    exact_shaping: bool,
    measurer: Option<&dyn TextMeasurer>,
) -> (CardOuterWidth, f32, f32) {
    let active_measurer = if exact_shaping { measurer } else { None };
    let scale = spec.font_scale.clamp(0.5, 3.0);
    let s_body = ((if spec.is_compact { 11.0 } else { 13.0 }) * scale).round();
    let s_sub = ((if spec.is_compact { 13.0 } else { 15.0 }) * scale).round();
    let line_h = s_body * 1.3;
    let sub_line_h = s_sub * 1.3;

    let h_pad = (spec.padding.left + spec.padding.right).max(0.0);
    let v_pad = (spec.padding.top + spec.padding.bottom).max(0.0);
    let header_body_gap = if spec.is_compact { 6.0 } else { 8.0 };
    let col_gap = if spec.is_compact { 10.0 } else { 12.0 };
    let right_spacing = if spec.is_compact { 4.0 } else { 6.0 };

    let avail_stream_w = (viewport_width - horizontal_stream_padding.max(0.0)).max(200.0);
    let eff_max_w = if matches!(mode, CardWidthMode::Expand) || max_card_width <= 0.0 {
        avail_stream_w
    } else {
        avail_stream_w.min(max_card_width.max(200.0))
    };

    let (width_len, card_outer_w) = match mode {
        CardWidthMode::Expand => (CardOuterWidth::Fill, avail_stream_w),
        CardWidthMode::Fixed => {
            if max_card_width > 0.0 {
                (CardOuterWidth::Fixed(eff_max_w), eff_max_w)
            } else {
                (CardOuterWidth::Fill, avail_stream_w)
            }
        }
        CardWidthMode::Tight => {
            let w = if exact_shaping {
                compute_universal_card_width(spec, avail_stream_w, max_card_width, active_measurer)
            } else {
                eff_max_w
            };
            (CardOuterWidth::Fixed(w), w)
        }
    };

    let max_inner_w = (eff_max_w - h_pad).max(120.0);
    let inner_width = (card_outer_w - h_pad).max(120.0);

    // 1. Header zone height
    let has_tall_right_buttons = spec
        .right_header_items
        .iter()
        .any(|it| it.horizontal_padding >= 12.0 || it.font_size >= 12.0);
    let has_pills = spec.is_matched
        || !spec.right_header_items.is_empty()
        || spec
            .header_items
            .iter()
            .any(|it| it.horizontal_padding > 0.0);
    let base_header_h = line_h.max(if has_tall_right_buttons {
        23.6
    } else if has_pills {
        19.0
    } else {
        17.0
    });

    let mut top_header_h = base_header_h;
    let sub_wrap_w = (inner_width - spec.sub_header_trailing_width.max(0.0)).max(40.0);
    for sub in &spec.sub_header_texts {
        if !sub.is_empty() {
            let sh = if let Some(m) = active_measurer {
                m.measure_text(sub, 11.0 * scale, sub_wrap_w)
                    .height
                    .max(15.0)
            } else {
                16.0
            };
            top_header_h += 2.0 + sh;
        }
    }
    if spec.extra_header_height > 0.0 {
        top_header_h += 2.0 + spec.extra_header_height;
    }

    // 2. Media + right column height
    let primary_media = spec.primary_media();
    let is_after_body_grid = matches!(
        primary_media,
        CardMediaSpec::Grid(ref g) if g.after_body && g.tile_count > 0
    );
    let (raw_has_media, media_w, media_h, push_down) =
        if matches!(primary_media, CardMediaSpec::Grid(_)) {
            resolve_media_dims(
                primary_media,
                inner_width,
                col_gap,
                scale,
                spec.footer_min_width,
            )
        } else {
            spec.resolve_media_zone_dims(
                max_inner_w,
                col_gap,
                scale,
                spec.footer_min_width,
            )
        };
    let has_media = raw_has_media && !is_after_body_grid;
    let right_col_w = if has_media && !push_down {
        (inner_width - media_w - col_gap).max(40.0)
    } else {
        inner_width
    };

    let mut right_items = 0usize;
    let mut right_h = 0.0f32;

    if let Some(ref heading) = spec.heading_text
        && !heading.is_empty()
    {
        let hh = if let Some(m) = active_measurer {
            m.measure_text(heading, s_sub, right_col_w)
                .height
                .max(sub_line_h)
        } else {
            let approx_chars = (right_col_w / (s_sub * 0.55)).max(12.0);
            let lines = ((heading.chars().count() as f32) / approx_chars)
                .ceil()
                .max(1.0);
            lines * sub_line_h
        };
        right_h += hh;
        right_items += 1;
    }

    if let Some(ref pills) = spec.wrapped_pills
        && pills.pill_count > 0
    {
        let (prefix_w, pill_w, pill_h) = if let Some(m) = active_measurer {
            let pw = pills.prefix_label.as_deref().map_or(0.0, |lbl| {
                m.measure_text(lbl, pills.font_size, right_col_w).width
            });
            let sz = m.measure_text(&pills.sample_label, pills.font_size, right_col_w);
            (pw, sz.width + pills.pill_horizontal_padding, sz.height + 2.0)
        } else {
            (45.0, 58.0, 16.3)
        };
        let mut row_x = prefix_w;
        let mut rows = 1usize;
        for _ in 0..pills.pill_count {
            if row_x > 0.0 && row_x + 6.0 + pill_w > right_col_w {
                rows += 1;
                row_x = pill_w;
            } else {
                row_x = if row_x > 0.0 {
                    row_x + 6.0 + pill_w
                } else {
                    pill_w
                };
            }
        }
        let rows_f = rows as f32;
        right_h += rows_f * pill_h + (rows_f - 1.0).max(0.0) * 4.0;
        right_items += 1;
    }

    if let Some(ref body) = spec.body_text
        && !body.is_empty()
    {
        let raw_body_h = if let Some(m) = active_measurer {
            m.measure_text(body, s_body, right_col_w)
                .height
                .max(line_h)
        } else {
            let approx_chars = (right_col_w / (s_body * 0.54)).max(12.0) as usize;
            let mut total_lines = 0usize;
            for line in body.split('\n') {
                let len = line.len();
                total_lines += if len == 0 {
                    1
                } else {
                    len.div_ceil(approx_chars)
                };
            }
            (total_lines.max(1) as f32) * line_h
        };
        let eff_body_h = if let Some(cap_h) = spec.body_max_collapsed_height
            && cap_h.is_finite()
            && cap_h > 0.0
            && raw_body_h > cap_h + 0.5
        {
            let toggle_h = (11.0 * scale).round() * 1.3 + 12.0;
            let visible_h = if spec.is_body_expanded {
                raw_body_h
            } else {
                cap_h
            };
            visible_h + toggle_h
        } else {
            raw_body_h
        };
        right_h += eff_body_h;
        right_items += 1;
    }

    if is_after_body_grid && raw_has_media {
        right_h += media_h;
        right_items += 1;
    }

    if spec.footer_height > 0.0 {
        right_h += spec.footer_height;
        right_items += 1;
    }

    if right_items > 1 {
        right_h += ((right_items - 1) as f32) * right_spacing;
    }

    let body_zone_h = if has_media {
        if push_down {
            if right_items > 0 {
                media_h + header_body_gap + right_h
            } else {
                media_h
            }
        } else {
            media_h.max(right_h)
        }
    } else {
        right_h
    };

    let mut inner_h = top_header_h;
    if has_media || right_items > 0 {
        inner_h += header_body_gap + body_zone_h;
    }
    if spec.extra_children_height > 0.0 {
        inner_h += 12.0 + spec.extra_children_height;
    }

    let outer_h = (v_pad + inner_h).max(24.0);
    (width_len, card_outer_w, outer_h)
}

/// Computes the horizontal overhead between a parent card's outer width and a nested child card's
/// outer width given the parent's [`CardPadding`] and vertical rail indent (`rail_indent_px`).
pub fn nested_card_rail_overhead(parent_padding: CardPadding, rail_indent_px: f32) -> f32 {
    (parent_padding.left + parent_padding.right).max(0.0) + rail_indent_px.max(0.0)
}

/// Computes the available outer width for a nested child card inside a parent card of outer width
/// `parent_outer_w`, subtracting `rail_overhead_px` and flooring at [`MIN_NESTED_CARD_WIDTH_PX`].
pub fn child_nested_avail_width(parent_outer_w: f32, rail_overhead_px: f32) -> f32 {
    (parent_outer_w - rail_overhead_px.max(0.0)).max(MIN_NESTED_CARD_WIDTH_PX)
}

/// Resolves the outer pixel width for a card (which may contain nested child cards) under
/// [`CardWidthMode`].
///
/// - [`CardWidthMode::Expand`]: fills `avail_w` (floored at [`MIN_NESTED_CARD_WIDTH_PX`]).
/// - [`CardWidthMode::Fixed`]: uses `avail_w.min(max_card_width.max(200.0))` when
///   `max_card_width > 0.0`, or `avail_w` otherwise (floored at [`MIN_NESTED_CARD_WIDTH_PX`]).
/// - [`CardWidthMode::Tight`]: shrink-to-fit width equal to
///   `own_tight_w.max(max_child_outer_w + rail_overhead_px)` (when `max_child_outer_w > 0.0`,
///   otherwise `own_tight_w`), clamped to `[MIN_NESTED_CARD_WIDTH_PX, effective_max]`.
pub fn compute_nested_card_outer_width(
    mode: CardWidthMode,
    max_card_width: f32,
    avail_w: f32,
    own_tight_w: f32,
    max_child_outer_w: f32,
    rail_overhead_px: f32,
) -> f32 {
    let eff_avail = avail_w.max(MIN_NESTED_CARD_WIDTH_PX);
    let eff_max = if max_card_width > 0.0 {
        eff_avail.min(max_card_width.max(200.0))
    } else {
        eff_avail
    }
    .max(MIN_NESTED_CARD_WIDTH_PX);

    match mode {
        CardWidthMode::Expand => eff_avail,
        CardWidthMode::Fixed => eff_max,
        CardWidthMode::Tight => {
            let child_needed = if max_child_outer_w > 0.0 {
                max_child_outer_w + rail_overhead_px.max(0.0)
            } else {
                0.0
            };
            own_tight_w
                .max(child_needed)
                .clamp(MIN_NESTED_CARD_WIDTH_PX, eff_max)
        }
    }
}

/// Resolved outer width tree for a card node and its nested children, returned by
/// [`resolve_nested_tree_outer_widths`].
#[derive(Debug, Clone, PartialEq)]
pub struct NestedCardWidthTree {
    /// Resolved outer pixel width of this card.
    pub outer_width: f32,
    /// Resolved outer width trees for each direct nested child, in the same order as `children_of`.
    pub children: Vec<NestedCardWidthTree>,
}

/// Recursively resolves outer pixel widths for a nested card tree rooted at `root` under
/// [`CardWidthMode`].
///
/// - `children_of(node)` returns the slice of direct nested child nodes.
/// - `measure_own_tight_width(node, avail_w)` computes the node's own natural `Tight` outer width
///   (excluding its nested children) within `avail_w`.
///
/// In [`CardWidthMode::Tight`], children are resolved bottom-up inside
/// [`child_nested_avail_width`] of the parent's `effective_max` so a wider child cleanly expands
/// its parent up to `effective_max`. In [`CardWidthMode::Fixed`] and [`CardWidthMode::Expand`],
/// each parent resolves its outer width top-down and passes `child_nested_avail_width` to its
/// children.
#[allow(clippy::too_many_arguments)]
pub fn resolve_nested_tree_outer_widths<T, FChildren, FMeasure>(
    root: &T,
    mode: CardWidthMode,
    max_card_width: f32,
    avail_w: f32,
    rail_overhead_px: f32,
    children_of: &FChildren,
    measure_own_tight_width: &FMeasure,
) -> NestedCardWidthTree
where
    FChildren: Fn(&T) -> &[T],
    FMeasure: Fn(&T, f32) -> f32,
{
    let eff_avail = avail_w.max(MIN_NESTED_CARD_WIDTH_PX);
    let eff_max = if max_card_width > 0.0 {
        eff_avail.min(max_card_width.max(200.0))
    } else {
        eff_avail
    }
    .max(MIN_NESTED_CARD_WIDTH_PX);

    match mode {
        CardWidthMode::Tight => {
            let child_avail = child_nested_avail_width(eff_max, rail_overhead_px);
            let children: Vec<NestedCardWidthTree> = children_of(root)
                .iter()
                .map(|child| {
                    resolve_nested_tree_outer_widths(
                        child,
                        mode,
                        max_card_width,
                        child_avail,
                        rail_overhead_px,
                        children_of,
                        measure_own_tight_width,
                    )
                })
                .collect();
            let max_child_w = children
                .iter()
                .map(|c| c.outer_width)
                .fold(0.0_f32, f32::max);
            let own_tight_w = measure_own_tight_width(root, eff_max);
            let outer_width = compute_nested_card_outer_width(
                mode,
                max_card_width,
                eff_avail,
                own_tight_w,
                max_child_w,
                rail_overhead_px,
            );
            NestedCardWidthTree {
                outer_width,
                children,
            }
        }
        CardWidthMode::Fixed | CardWidthMode::Expand => {
            let outer_width = compute_nested_card_outer_width(
                mode,
                max_card_width,
                eff_avail,
                0.0,
                0.0,
                rail_overhead_px,
            );
            let child_avail = child_nested_avail_width(outer_width, rail_overhead_px);
            let children: Vec<NestedCardWidthTree> = children_of(root)
                .iter()
                .map(|child| {
                    resolve_nested_tree_outer_widths(
                        child,
                        mode,
                        max_card_width,
                        child_avail,
                        rail_overhead_px,
                        children_of,
                        measure_own_tight_width,
                    )
                })
                .collect();
            NestedCardWidthTree {
                outer_width,
                children,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestNode {
        natural_w: f32,
        children: Vec<TestNode>,
    }

    fn leaf(natural_w: f32) -> TestNode {
        TestNode {
            natural_w,
            children: Vec::new(),
        }
    }

    fn node(natural_w: f32, children: Vec<TestNode>) -> TestNode {
        TestNode {
            natural_w,
            children,
        }
    }

    fn resolve_test_tree(
        root: &TestNode,
        mode: CardWidthMode,
        max_card_width: f32,
        avail_w: f32,
        rail_overhead_px: f32,
    ) -> NestedCardWidthTree {
        resolve_nested_tree_outer_widths(
            root,
            mode,
            max_card_width,
            avail_w,
            rail_overhead_px,
            &|n| n.children.as_slice(),
            &|n, cap| n.natural_w.min(cap),
        )
    }

    #[test]
    fn test_nested_rail_overhead_and_child_avail_width() {
        assert_eq!(NESTED_CARD_RAIL_INDENT_PX, 20.0);
        assert_eq!(NESTED_CARD_RAIL_OVERHEAD_PX, 48.0);
        assert_eq!(
            nested_card_rail_overhead(CardPadding::from([10.0, 14.0]), NESTED_CARD_RAIL_INDENT_PX),
            48.0
        );
        assert_eq!(
            nested_card_rail_overhead(CardPadding::from([8.0, 12.0]), 16.0),
            40.0
        );
        assert_eq!(child_nested_avail_width(720.0, 48.0), 672.0);
        // Floors at MIN_NESTED_CARD_WIDTH_PX for deeply nested narrow containers.
        assert_eq!(child_nested_avail_width(160.0, 48.0), MIN_NESTED_CARD_WIDTH_PX);
        assert_eq!(child_nested_avail_width(100.0, 48.0), MIN_NESTED_CARD_WIDTH_PX);
    }

    #[test]
    fn test_compute_nested_card_outer_width_single_level_modes() {
        // Tight without children
        assert_eq!(
            compute_nested_card_outer_width(
                CardWidthMode::Tight,
                720.0,
                1000.0,
                340.0,
                0.0,
                NESTED_CARD_RAIL_OVERHEAD_PX,
            ),
            340.0
        );
        // Tight with wider child expands parent by child + overhead
        assert_eq!(
            compute_nested_card_outer_width(
                CardWidthMode::Tight,
                720.0,
                1000.0,
                340.0,
                500.0,
                NESTED_CARD_RAIL_OVERHEAD_PX,
            ),
            548.0
        );
        // Tight capped by max_card_width
        assert_eq!(
            compute_nested_card_outer_width(
                CardWidthMode::Tight,
                720.0,
                1000.0,
                340.0,
                700.0,
                NESTED_CARD_RAIL_OVERHEAD_PX,
            ),
            720.0
        );
        // Tight capped by avail_w when narrower than max_card_width
        assert_eq!(
            compute_nested_card_outer_width(
                CardWidthMode::Tight,
                720.0,
                500.0,
                340.0,
                700.0,
                NESTED_CARD_RAIL_OVERHEAD_PX,
            ),
            500.0
        );
        // Fixed honors max_card_width and avail_w
        assert_eq!(
            compute_nested_card_outer_width(
                CardWidthMode::Fixed,
                720.0,
                1000.0,
                340.0,
                0.0,
                NESTED_CARD_RAIL_OVERHEAD_PX,
            ),
            720.0
        );
        assert_eq!(
            compute_nested_card_outer_width(
                CardWidthMode::Fixed,
                720.0,
                500.0,
                340.0,
                0.0,
                NESTED_CARD_RAIL_OVERHEAD_PX,
            ),
            500.0
        );
        // Fixed with unbounded max_card_width (0.0) uses avail_w
        assert_eq!(
            compute_nested_card_outer_width(
                CardWidthMode::Fixed,
                0.0,
                960.0,
                340.0,
                0.0,
                NESTED_CARD_RAIL_OVERHEAD_PX,
            ),
            960.0
        );
        // Expand always uses avail_w regardless of max_card_width
        assert_eq!(
            compute_nested_card_outer_width(
                CardWidthMode::Expand,
                720.0,
                1100.0,
                340.0,
                0.0,
                NESTED_CARD_RAIL_OVERHEAD_PX,
            ),
            1100.0
        );
    }

    #[test]
    fn test_resolve_nested_tree_outer_widths_one_two_and_three_levels_tight() {
        let oh = NESTED_CARD_RAIL_OVERHEAD_PX; // 48.0

        // 1-level tree (root only)
        let one_level = leaf(380.0);
        let r1 = resolve_test_tree(&one_level, CardWidthMode::Tight, 720.0, 1000.0, oh);
        assert_eq!(r1.outer_width, 380.0);
        assert!(r1.children.is_empty());

        // 2-level tree where child is wider than parent: parent expands to child + 48
        let two_level = node(300.0, vec![leaf(260.0), leaf(500.0)]);
        let r2 = resolve_test_tree(&two_level, CardWidthMode::Tight, 720.0, 1000.0, oh);
        assert_eq!(r2.children[0].outer_width, 260.0);
        assert_eq!(r2.children[1].outer_width, 500.0);
        assert_eq!(r2.outer_width, 548.0);

        // 3-level tree where grandchild is widest: propagates up through child to root
        let three_level = node(
            280.0,
            vec![node(320.0, vec![leaf(560.0)])],
        );
        let r3 = resolve_test_tree(&three_level, CardWidthMode::Tight, 720.0, 1000.0, oh);
        assert_eq!(r3.children[0].children[0].outer_width, 560.0);
        assert_eq!(r3.children[0].outer_width, 608.0);
        assert_eq!(r3.outer_width, 656.0);

        // Narrow viewport avail_w = 500.0 clamps every level
        let r3_clamped = resolve_test_tree(&three_level, CardWidthMode::Tight, 720.0, 500.0, oh);
        assert_eq!(r3_clamped.outer_width, 500.0);
        assert_eq!(r3_clamped.children[0].outer_width, 452.0);
        assert_eq!(r3_clamped.children[0].children[0].outer_width, 404.0);
    }

    #[test]
    fn test_resolve_nested_tree_outer_widths_fixed_and_expand_three_levels() {
        let oh = NESTED_CARD_RAIL_OVERHEAD_PX; // 48.0
        let tree = node(280.0, vec![node(320.0, vec![leaf(240.0)])]);

        // Fixed (max_card_width = 720, avail_w = 1000): 720 -> 672 -> 624
        let fixed = resolve_test_tree(&tree, CardWidthMode::Fixed, 720.0, 1000.0, oh);
        assert_eq!(fixed.outer_width, 720.0);
        assert_eq!(fixed.children[0].outer_width, 672.0);
        assert_eq!(fixed.children[0].children[0].outer_width, 624.0);

        // Fixed clamped by narrow avail_w = 500: 500 -> 452 -> 404
        let fixed_narrow = resolve_test_tree(&tree, CardWidthMode::Fixed, 720.0, 500.0, oh);
        assert_eq!(fixed_narrow.outer_width, 500.0);
        assert_eq!(fixed_narrow.children[0].outer_width, 452.0);
        assert_eq!(fixed_narrow.children[0].children[0].outer_width, 404.0);

        // Expand (max_card_width = 720 ignored, avail_w = 1000): 1000 -> 952 -> 904
        let expand = resolve_test_tree(&tree, CardWidthMode::Expand, 720.0, 1000.0, oh);
        assert_eq!(expand.outer_width, 1000.0);
        assert_eq!(expand.children[0].outer_width, 952.0);
        assert_eq!(expand.children[0].children[0].outer_width, 904.0);
    }

    #[test]
    fn test_card_badge_and_action_spec_builders() {
        let badge = CardBadgeSpec::with_icon(crate::IconId::Thumbtack, "Pinned", CardActionTone::Accent);
        assert_eq!(badge.icon, Some(crate::IconId::Thumbtack));
        assert_eq!(badge.label, "Pinned");
        assert_eq!(badge.tone, CardActionTone::Accent);

        let action = CardActionSpec::button(Some(crate::IconId::Heart), "42", 7u32)
            .tone(CardActionTone::Danger)
            .active(true)
            .tooltip("Like");
        assert_eq!(action.icon, Some(crate::IconId::Heart));
        assert_eq!(action.label, "42");
        assert!(action.active);
        assert_eq!(action.tone, CardActionTone::Danger);
        assert_eq!(action.tooltip.as_deref(), Some("Like"));
        assert_eq!(action.on_press, Some(7u32));
    }
}
