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
/// Maximum wrapped visual lines (`3`) reserved for a catalog subject/title header.
pub const CATALOG_MAX_SUBJECT_ROWS: usize = 3;
/// Maximum combined wrapped visual lines (`6`) shared by catalog title + teaser body when a
/// thumbnail is present.
pub const CATALOG_MAX_TEASER_ROWS: usize = 6;
/// Maximum wrapped visual lines (`10`) reserved for teaser body on text-only tiles (no thumbnail).
pub const CATALOG_TEXT_ONLY_MAX_TEASER_ROWS: usize = 10;
/// Standard horizontal & vertical gap (`12.0`px) between `Gallery` and `Catalog` grid cards.
pub const GRID_CARD_GAP: f32 = 12.0;
/// Standard outer viewport padding (`16.0`px) around `Gallery` and `Catalog` grids.
pub const GRID_VIEWPORT_PADDING: f32 = 16.0;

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

/// Toolkit-agnostic data model for a single tile inside a shared [`CatalogGrid`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogTileSpec {
    /// Stable stream item key (`status_id`, submission key, thread number, etc.).
    pub item_key: u64,
    /// Optional thumbnail image key (`None` renders a clean text-only tile with expanded teaser).
    pub thumbnail: Option<MediaKey>,
    /// Optional media-type overlay badge on the thumbnail (e.g. `"GIF"`, `"Video"`, `"1/4"`, `"Spoiler"`).
    pub media_badge: Option<String>,
    /// When `true`, conceals the thumbnail behind a sensitive/NSFW blur overlay.
    pub sensitive_blurred: bool,
    /// Compact top eyebrow line (e.g. `"@rustlang · 2h"`, `"r/rust · 1h"`, `"/g/"`).
    pub header_eyebrow: Option<String>,
    /// Optional bold title / subject / author display name.
    pub title: Option<String>,
    /// Optional flair / category pill (e.g. `"Showcase"`, `"Long-Form"`).
    pub flair: Option<String>,
    /// Plain-text teaser snippet (clamped to ~4 lines with thumbnail or ~10 lines on text-only tiles).
    pub teaser: String,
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
}
