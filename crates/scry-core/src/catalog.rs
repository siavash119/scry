//! Toolkit-agnostic [`CatalogGrid`] / [`CatalogTileSpec`] view-mode model, uniform card geometry,
//! and 2D grid keyboard navigation shared across plugins and UI frontends.

use serde::{Deserialize, Serialize};

use crate::MediaKey;

/// Canonical outer pixel width (`186.0`px) for a `Catalog` grid card across frontends.
pub const CATALOG_CARD_OUTER_WIDTH: f32 = 186.0;
/// Canonical inner content width (`170.0`px) inside a `Catalog` grid card (`186 - 2 * 8`).
pub const CATALOG_CARD_INNER_WIDTH: f32 = 170.0;
/// Canonical thumbnail bounding box (`150.0`px) inside a `Catalog` grid card.
pub const CATALOG_CARD_THUMB_BOX: f32 = 150.0;
/// Placeholder thumbnail height (`64.0`px) for text-only items in tight imageboard layouts.
pub const CATALOG_NO_FILE_TIGHT_SLOT_H: f32 = 64.0;
/// Maximum wrapped visual lines (`3`) reserved for a catalog subject/title header with a thumbnail.
pub const CATALOG_MAX_SUBJECT_ROWS: usize = 3;
/// Maximum wrapped visual lines (`6`) reserved for a catalog subject/title header on text-only tiles.
pub const CATALOG_TEXT_ONLY_MAX_SUBJECT_ROWS: usize = 6;
/// Maximum combined wrapped visual lines (`6`) shared by catalog title + teaser body when a
/// thumbnail is present.
pub const CATALOG_MAX_TEASER_ROWS: usize = 6;
/// Maximum wrapped visual lines (`14`) reserved for teaser body on text-only tiles (no thumbnail).
pub const CATALOG_TEXT_ONLY_MAX_TEASER_ROWS: usize = 14;
/// Maximum title characters shown on a catalog tile with a thumbnail.
pub const CATALOG_TITLE_MAX_CHARS_WITH_THUMB: usize = 64;
/// Maximum title characters shown on a text-only catalog tile (no thumbnail).
pub const CATALOG_TITLE_MAX_CHARS_TEXT_ONLY: usize = 160;
/// Maximum teaser characters shown on a catalog tile with a thumbnail.
pub const CATALOG_TEASER_MAX_CHARS_WITH_THUMB: usize = 180;
/// Maximum teaser characters shown on a text-only catalog tile (no thumbnail).
pub const CATALOG_TEASER_MAX_CHARS_TEXT_ONLY: usize = 480;
/// Standard horizontal & vertical gap (`12.0`px) between `Gallery` and `Catalog` grid cards.
pub const GRID_CARD_GAP: f32 = 12.0;
/// Standard outer viewport padding (`16.0`px) around `Gallery` and `Catalog` grids.
pub const GRID_VIEWPORT_PADDING: f32 = 16.0;
/// Stable sentinel stream item key for the trailing `Load More` tile in shared `CatalogGrid` views.
/// Placed strictly below [`crate::virtual_stream::VIRTUAL_STREAM_SENTINEL_START`] and below
/// `clamp_stream_item_key`'s ceiling (`VIRTUAL_STREAM_SENTINEL_START - 1`) so it never collides
/// with virtual-column spacers or clamped post keys.
pub const CATALOG_LOAD_MORE_ITEM_KEY: u64 =
    crate::virtual_stream::VIRTUAL_STREAM_SENTINEL_START - 2;

/// Controls how Gallery and Catalog mode cards size their vertical height (`Tight` vs `Fixed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GalleryLayoutMode {
    /// Hug each card's thumbnail and text content without vertical letterboxing.
    #[default]
    Tight,
    /// Allocate uniform media (`150×150`) and text slots so every card has the exact same height.
    Fixed,
}

impl GalleryLayoutMode {
    pub const ALL: [Self; 2] = [Self::Tight, Self::Fixed];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Tight => "Tight (Hug Content)",
            Self::Fixed => "Fixed (Uniform Grid)",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Tight => "Tight",
            Self::Fixed => "Fixed",
        }
    }
}

/// Per-tab / default layout projection mode for feed & listing routes (X feeds, Reddit listings):
/// vertical `UniversalCard` stream (`Stream`, default) vs. 2D uniform-column `CatalogGrid` (`Catalog`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListingViewMode {
    #[default]
    Stream,
    Catalog,
}

impl ListingViewMode {
    pub const ALL: [Self; 2] = [Self::Stream, Self::Catalog];

    pub const fn toggle(self) -> Self {
        match self {
            Self::Stream => Self::Catalog,
            Self::Catalog => Self::Stream,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Stream => "Stream",
            Self::Catalog => "Catalog (Grid)",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Stream => "Stream",
            Self::Catalog => "Catalog",
        }
    }
}

/// Keyboard navigation style inside 2D `Catalog` grids (`Linear` vs `VimGrid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogNavigationMode {
    /// Linear index stepping (`j`/`k` advance or retreat one tile sequentially).
    #[default]
    Linear,
    /// 2D Vim grid navigation (`h` left, `j` down one row, `k` up one row, `l` right).
    VimGrid,
}

impl CatalogNavigationMode {
    pub const ALL: [Self; 2] = [Self::Linear, Self::VimGrid];

    pub const fn toggle(self) -> Self {
        match self {
            Self::Linear => Self::VimGrid,
            Self::VimGrid => Self::Linear,
        }
    }

    pub const fn is_2d(self) -> bool {
        matches!(self, Self::VimGrid)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Linear => "Linear (Sequential)",
            Self::VimGrid => "Vim Grid (2D)",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::VimGrid => "Vim Grid",
        }
    }
}

/// Cardinal direction for 2D [`CatalogGrid`] keyboard stepping (`h`/`l`/`k`/`j`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CatalogGridDir {
    Left,
    Right,
    Up,
    Down,
}

/// Steps a focused tile index inside a 2D uniform-column catalog grid (`0..total`, `cols` columns).
///
/// - When `grid_nav_2d == true`: `Left`/`Right` step horizontally within the current row (clamped
///   to row start/end); `Up`/`Down` step vertically by `cols * count` (staying on `current` when
///   already on the first/last row, clamping partial bottom rows to `total - 1`).
/// - When `grid_nav_2d == false`: `Down`/`Right` step forward by `count`, `Up`/`Left` step backward
///   by `count` (linear order).
pub fn step_catalog_grid(
    current: usize,
    total: usize,
    cols: usize,
    dir: CatalogGridDir,
    grid_nav_2d: bool,
    count: usize,
) -> usize {
    if total == 0 {
        return 0;
    }
    let last = total - 1;
    let cur = current.min(last);
    let step = count.max(1);
    let cols = cols.max(1);

    if !grid_nav_2d {
        return match dir {
            CatalogGridDir::Right | CatalogGridDir::Down => cur.saturating_add(step).min(last),
            CatalogGridDir::Left | CatalogGridDir::Up => cur.saturating_sub(step),
        };
    }

    let row = cur / cols;
    let last_row = last / cols;
    let row_start = row.saturating_mul(cols);
    let row_end = row_start
        .saturating_add(cols)
        .saturating_sub(1)
        .min(last);

    match dir {
        CatalogGridDir::Left => cur.saturating_sub(step).max(row_start),
        CatalogGridDir::Right => cur.saturating_add(step).min(row_end),
        CatalogGridDir::Down => {
            if row >= last_row {
                return cur;
            }
            let delta = cols.saturating_mul(step);
            cur.saturating_add(delta).min(last)
        }
        CatalogGridDir::Up => {
            if row == 0 {
                return cur;
            }
            let delta = cols.saturating_mul(step);
            if cur < delta {
                cur % cols
            } else {
                cur - delta
            }
        }
    }
}

/// Uniform font-scaled geometry metrics for a shared [`CatalogTileSpec`] card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CatalogCardMetrics {
    pub outer_width: f32,
    pub inner_width: f32,
    pub thumb_box: f32,
    pub eyebrow_font_pt: f32,
    pub title_font_pt: f32,
    pub teaser_font_pt: f32,
    pub stats_font_pt: f32,
    pub card_height: f32,
}

/// Computes uniform font-scaled [`CatalogCardMetrics`] for a shared `CatalogGrid` card.
pub fn compute_catalog_card_metrics(font_scale: f32) -> CatalogCardMetrics {
    let scale = if font_scale.is_finite() {
        font_scale.clamp(0.5, 3.0)
    } else {
        1.0
    };
    let eyebrow_font_pt = (10.0 * scale).round();
    let title_font_pt = (11.5 * scale).round();
    let teaser_font_pt = (11.0 * scale).round();
    let stats_font_pt = (10.5 * scale).round();
    let line_h = (teaser_font_pt * 1.32).ceil();
    // Uniform row height: padding (16) + eyebrow (16) + thumb (150) + title/teaser (~5 lines) + stats (18) + gaps (18)
    let card_height = (16.0
        + (eyebrow_font_pt * 1.4).ceil()
        + CATALOG_CARD_THUMB_BOX
        + line_h * 5.0
        + (stats_font_pt * 1.5).ceil()
        + 18.0)
        .ceil();
    CatalogCardMetrics {
        outer_width: CATALOG_CARD_OUTER_WIDTH,
        inner_width: CATALOG_CARD_INNER_WIDTH,
        thumb_box: CATALOG_CARD_THUMB_BOX,
        eyebrow_font_pt,
        title_font_pt,
        teaser_font_pt,
        stats_font_pt,
        card_height,
    }
}

/// Computes the rendered `(width, height)` of a catalog tile's thumbnail slot.
///
/// - In [`GalleryLayoutMode::Fixed`]: always returns `(thumb_box, thumb_box)` for uniform rows.
/// - In [`GalleryLayoutMode::Tight`]: fits `dims` inside `thumb_box × thumb_box` preserving aspect
///   ratio so wide images hug tightly without vertical letterbox space above/below (clamping
///   rendered height to `[40.0, thumb_box]`). Falls back to `(thumb_box, thumb_box)` when natural
///   dimensions are not yet known.
pub fn compute_catalog_thumb_slot_size(
    thumb_box: f32,
    dims: Option<(u32, u32)>,
    layout_mode: GalleryLayoutMode,
) -> (f32, f32) {
    let box_px = thumb_box.max(40.0);
    if layout_mode == GalleryLayoutMode::Fixed {
        return (box_px, box_px);
    }
    if let Some((w, h)) = dims
        && w > 0
        && h > 0
    {
        let wf = w as f32;
        let hf = h as f32;
        let scale = (box_px / wf).min(box_px / hf);
        let fit_w = (wf * scale).clamp(40.0, box_px);
        let fit_h = (hf * scale).clamp(40.0, box_px);
        return (fit_w, fit_h);
    }
    (box_px, box_px)
}

/// Computes the effective card height for a [`CatalogTileSpec`] under [`GalleryLayoutMode`].
///
/// - [`GalleryLayoutMode::Fixed`]: returns `metrics.card_height` (uniform across all tiles).
/// - [`GalleryLayoutMode::Tight`]: hugs the tile's actual eyebrow, aspect-fitted thumbnail (if any),
///   wrapped title/teaser lines, and stats line cleanly (capped at `metrics.card_height`).
pub fn compute_catalog_tile_height(
    spec: &CatalogTileSpec,
    metrics: CatalogCardMetrics,
    layout_mode: GalleryLayoutMode,
) -> f32 {
    if layout_mode == GalleryLayoutMode::Fixed {
        return metrics.card_height;
    }
    let mut h = 16.0; // top + bottom card padding (8 + 8)
    let mut sections = 0usize;

    let show_eyebrow_row = spec.header_eyebrow.is_some()
        || spec.flair.is_some()
        || (spec.is_sticky && spec.stats_line.trim().is_empty());
    if show_eyebrow_row {
        h += (metrics.eyebrow_font_pt * 1.45).ceil();
        sections += 1;
    }

    let has_thumb = spec.thumbnail.is_some() || spec.placeholder_thumbnail;
    if has_thumb {
        let (_, thumb_h) =
            compute_catalog_thumb_slot_size(metrics.thumb_box, spec.thumbnail_dims, layout_mode);
        h += thumb_h;
        sections += 1;
    }

    let approx_chars_per_line =
        ((metrics.inner_width / (metrics.teaser_font_pt * 0.56)).floor() as usize).max(12);
    let title_chars_per_line =
        ((metrics.inner_width / (metrics.title_font_pt * 0.60)).floor() as usize).max(10);

    let title_max_chars = if has_thumb {
        CATALOG_TITLE_MAX_CHARS_WITH_THUMB
    } else {
        CATALOG_TITLE_MAX_CHARS_TEXT_ONLY
    };
    let teaser_max_chars = if has_thumb {
        CATALOG_TEASER_MAX_CHARS_WITH_THUMB
    } else {
        CATALOG_TEASER_MAX_CHARS_TEXT_ONLY
    };
    let max_title_lines = if has_thumb {
        CATALOG_MAX_SUBJECT_ROWS
    } else {
        CATALOG_TEXT_ONLY_MAX_SUBJECT_ROWS
    };

    let teaser_line_h = (metrics.teaser_font_pt * 1.32).ceil();
    let title_line_h = (metrics.title_font_pt * 1.32).ceil();
    let title_lines = if let Some(ref title) = spec.title
        && !title.trim().is_empty()
    {
        let chars = title.trim().chars().count().min(title_max_chars);
        chars.div_ceil(title_chars_per_line).clamp(1, max_title_lines)
    } else {
        0
    };
    let max_teaser_lines = if has_thumb {
        CATALOG_MAX_TEASER_ROWS.saturating_sub(title_lines)
    } else {
        CATALOG_TEXT_ONLY_MAX_TEASER_ROWS
    };

    let mut text_h = 0.0;
    if title_lines > 0 {
        text_h += (title_lines as f32) * title_line_h;
    }
    let teaser_chars = if !spec.teaser_spans.is_empty() {
        let mut count = 0usize;
        for span in &spec.teaser_spans {
            count = count.saturating_add(span.text.chars().count());
            if count >= teaser_max_chars {
                count = teaser_max_chars;
                break;
            }
        }
        count
    } else {
        spec.teaser.trim().chars().count().min(teaser_max_chars)
    };
    if max_teaser_lines > 0 && teaser_chars > 0 {
        let lines = teaser_chars
            .div_ceil(approx_chars_per_line)
            .clamp(1, max_teaser_lines);
        if text_h > 0.0 {
            text_h += 3.0;
        }
        text_h += (lines as f32) * teaser_line_h;
    }
    if has_thumb {
        text_h = text_h.min((CATALOG_MAX_TEASER_ROWS as f32) * teaser_line_h);
    }
    if text_h > 0.0 {
        h += text_h + 4.0;
        sections += 1;
    }

    if !spec.stats_line.trim().is_empty() {
        h += (metrics.stats_font_pt * 1.5).ceil();
        sections += 1;
    }

    if sections > 1 {
        h += ((sections - 1) as f32) * 4.0;
    }

    let min_h = 72.0;
    h.ceil().clamp(min_h, metrics.card_height)
}

/// Computes the approximate visible item index range `[start..end)` for a multi-column
/// [`CatalogGrid`] viewport given `scroll_y` and viewport dimensions.
pub fn visible_catalog_grid_range(
    total_items: usize,
    viewport_width: f32,
    viewport_height: f32,
    scroll_y: f32,
    font_scale: f32,
) -> std::ops::Range<usize> {
    if total_items == 0 {
        return 0..0;
    }
    let metrics = compute_catalog_card_metrics(font_scale);
    let avail_w = (viewport_width - GRID_VIEWPORT_PADDING * 2.0).max(200.0);
    let cols = (((avail_w + GRID_CARD_GAP) / (metrics.outer_width + GRID_CARD_GAP)).floor()
        as usize)
        .max(1);
    let row_h = (metrics.card_height + GRID_CARD_GAP).max(1.0);
    let start_row = (scroll_y.max(0.0) / row_h).floor().max(0.0) as usize;
    let vis_rows = ((viewport_height.max(120.0) / row_h).ceil() as usize).saturating_add(2);
    let start = start_row.saturating_mul(cols).min(total_items);
    let end = start_row
        .saturating_add(vis_rows)
        .saturating_mul(cols)
        .min(total_items);
    start..end
}

/// Toolkit-agnostic data model for a single tile inside a shared [`CatalogGrid`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CatalogTileSpec {
    /// Stable stream item key (`status_id`, submission key, thread number, etc.).
    pub item_key: u64,
    /// Optional thumbnail image key (`None` renders a clean text-only tile with expanded teaser
    /// unless `placeholder_thumbnail` is `true`).
    pub thumbnail: Option<MediaKey>,
    /// When `true` and `thumbnail` is `None`, renders a themed placeholder thumbnail slot (used
    /// for imageboard threads that have an attached file whose thumbnail is not yet cached).
    pub placeholder_thumbnail: bool,
    /// Optional natural pixel dimensions `(width, height)` of `thumbnail`, used in
    /// [`GalleryLayoutMode::Tight`] to hug the fitted image aspect ratio without letterbox space.
    pub thumbnail_dims: Option<(u32, u32)>,
    /// Optional media-type overlay badge on the thumbnail (e.g. `"GIF"`, `"Video"`, `"1/4"`, `"Spoiler"`).
    pub media_badge: Option<String>,
    /// When `true`, conceals the thumbnail behind a sensitive/NSFW blur overlay.
    pub sensitive_blurred: bool,
    /// Compact top eyebrow line (e.g. `"@rustlang · 2h"`, `"r/rust · 1h"`, `"/g/"`).
    pub header_eyebrow: Option<String>,
    /// Optional title / subject / author display name (bold by default; normal weight when
    /// `title_normal_weight` is `true`).
    pub title: Option<String>,
    /// When `true`, renders `title` in normal font weight instead of bold (used by Reddit
    /// catalog tiles so long headlines read comfortably).
    pub title_normal_weight: bool,
    /// When `true`, renders `title` in the theme's accent color (`palette.accent`, used for
    /// imageboard thread subjects).
    pub title_accent: bool,
    /// Optional flair / category pill (e.g. `"Showcase"`, `"Long-Form"`).
    pub flair: Option<String>,
    /// Plain-text teaser snippet (clamped to ~4 lines with thumbnail or ~10 lines on text-only tiles).
    pub teaser: String,
    /// Optional pre-tokenized rich-text spans for `teaser` (e.g. Chan inline quote-links `>>12345`,
    /// `>greentext`, `<pinktext`, `[code]`, `[spoiler]`, `[math]`). When non-empty, frontends
    /// render these styled spans truncated to the tile's teaser character limit, falling back to
    /// plain `teaser` when empty.
    pub teaser_spans: Vec<crate::RichTextSpan<()>>,
    /// When `true`, renders `teaser` in the theme's URL/link accent color (`palette.accent`)
    /// instead of `text_secondary` (used when `teaser` displays an external link domain).
    pub teaser_is_link: bool,
    /// Bottom stats line (e.g. `"R: 42 / I: 12"`, `"42 replies · 318 RP · 2.5K likes"`, `"▲ 1.4K · 94 comments"`).
    pub stats_line: String,
    /// Keyboard focus state (accent border).
    pub is_focused: bool,
    /// Search match highlight state.
    pub is_matched: bool,
    /// Stream selection state.
    pub is_selected: bool,
    /// Pinned / sticky indicator.
    pub is_sticky: bool,
    /// Locked / closed thread indicator (`IconId::Lock`).
    pub is_closed: bool,
    /// Optional deterministic `HintMode` target identifier for rendering a corner `HintLabel` badge.
    pub hint_id: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_view_mode_defaults_to_stream_and_toggles() {
        assert_eq!(ListingViewMode::default(), ListingViewMode::Stream);
        assert_eq!(ListingViewMode::Stream.toggle(), ListingViewMode::Catalog);
        assert_eq!(ListingViewMode::Catalog.toggle(), ListingViewMode::Stream);
    }

    #[test]
    fn step_catalog_grid_2d_and_linear_navigation() {
        // 10 items in 4 columns:
        // [0, 1, 2, 3]
        // [4, 5, 6, 7]
        // [8, 9]
        assert_eq!(step_catalog_grid(1, 10, 4, CatalogGridDir::Down, true, 1), 5);
        assert_eq!(step_catalog_grid(5, 10, 4, CatalogGridDir::Down, true, 1), 9);
        assert_eq!(step_catalog_grid(6, 10, 4, CatalogGridDir::Down, true, 1), 9);
        assert_eq!(step_catalog_grid(9, 10, 4, CatalogGridDir::Down, true, 1), 9);
        assert_eq!(step_catalog_grid(9, 10, 4, CatalogGridDir::Up, true, 1), 5);
        assert_eq!(step_catalog_grid(5, 10, 4, CatalogGridDir::Left, true, 1), 4);
        assert_eq!(step_catalog_grid(4, 10, 4, CatalogGridDir::Left, true, 1), 4);
        assert_eq!(step_catalog_grid(5, 10, 4, CatalogGridDir::Right, true, 2), 7);
        assert_eq!(step_catalog_grid(7, 10, 4, CatalogGridDir::Right, true, 1), 7);
        assert_eq!(step_catalog_grid(1, 10, 4, CatalogGridDir::Up, true, 1), 1);
        assert_eq!(step_catalog_grid(5, 10, 4, CatalogGridDir::Up, true, 5), 1);
        // Linear mode steps by 1 on Down/Up
        assert_eq!(step_catalog_grid(1, 10, 4, CatalogGridDir::Down, false, 1), 2);
        assert_eq!(step_catalog_grid(1, 10, 4, CatalogGridDir::Up, false, 1), 0);
        assert_eq!(step_catalog_grid(0, 0, 4, CatalogGridDir::Down, true, 1), 0);
    }

    #[test]
    fn tight_catalog_tile_height_hugs_short_text_only_content() {
        let metrics = compute_catalog_card_metrics(1.0);
        let short_tile = CatalogTileSpec {
            item_key: 1,
            thumbnail: None,
            thumbnail_dims: None,
            media_badge: None,
            sensitive_blurred: false,
            header_eyebrow: Some("r/rust · 1h".to_string()),
            title: Some("Short title".to_string()),
            title_normal_weight: false,
            flair: None,
            teaser: "Brief note.".to_string(),
            teaser_is_link: false,
            stats_line: "▲ 10 · 2 comments".to_string(),
            is_focused: false,
            is_matched: false,
            is_selected: false,
            is_sticky: false,
            hint_id: None,
            ..Default::default()
        };
        let fixed_h = compute_catalog_tile_height(&short_tile, metrics, GalleryLayoutMode::Fixed);
        let tight_h = compute_catalog_tile_height(&short_tile, metrics, GalleryLayoutMode::Tight);
        assert_eq!(fixed_h, metrics.card_height);
        assert!(
            tight_h < fixed_h - 60.0,
            "Tight text-only tile ({tight_h}) should hug content well below Fixed ({fixed_h})"
        );
    }

    #[test]
    fn catalog_navigation_mode_defaults_toggles_and_roundtrips_serde() {
        assert_eq!(CatalogNavigationMode::default(), CatalogNavigationMode::Linear);
        assert!(!CatalogNavigationMode::Linear.is_2d());
        assert!(CatalogNavigationMode::VimGrid.is_2d());
        assert_eq!(
            CatalogNavigationMode::Linear.toggle(),
            CatalogNavigationMode::VimGrid
        );
        assert_eq!(
            CatalogNavigationMode::VimGrid.toggle(),
            CatalogNavigationMode::Linear
        );
        let json = serde_json::to_string(&CatalogNavigationMode::VimGrid).expect("serialize");
        assert_eq!(json, "\"vim_grid\"");
        let parsed: CatalogNavigationMode = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed, CatalogNavigationMode::VimGrid);
    }

    #[test]
    fn tight_catalog_thumb_slot_hugs_wide_images_without_letterbox() {
        let (fw, fh) = compute_catalog_thumb_slot_size(150.0, Some((1600, 900)), GalleryLayoutMode::Fixed);
        assert_eq!((fw, fh), (150.0, 150.0));
        let (tw, th) = compute_catalog_thumb_slot_size(150.0, Some((1600, 900)), GalleryLayoutMode::Tight);
        assert!((tw - 150.0).abs() < 0.5);
        assert!((th - 84.375).abs() < 0.5, "16:9 tight thumb height should be ~84.4px, got {th}");
    }

    #[test]
    fn tight_catalog_tile_height_measures_teaser_spans_when_plain_teaser_empty() {
        let metrics = compute_catalog_card_metrics(1.0);
        let empty_tile = CatalogTileSpec {
            item_key: 1,
            stats_line: "R: 1 / I: 0".to_string(),
            ..Default::default()
        };
        let rich_tile = CatalogTileSpec {
            item_key: 2,
            teaser_spans: vec![
                crate::RichTextSpan::styled(">>123456", crate::RichTextStyle::QuoteLink),
                crate::RichTextSpan::plain(
                    " A long multi-line rich teaser whose height must be measured from teaser_spans even when plain teaser is empty.",
                ),
            ],
            stats_line: "R: 1 / I: 0".to_string(),
            ..Default::default()
        };
        let empty_h = compute_catalog_tile_height(&empty_tile, metrics, GalleryLayoutMode::Tight);
        let rich_h = compute_catalog_tile_height(&rich_tile, metrics, GalleryLayoutMode::Tight);
        assert!(
            rich_h > empty_h + 30.0,
            "rich teaser_spans tile ({rich_h}) must allocate teaser height above empty tile ({empty_h})"
        );
    }
}
