//! Toolkit-agnostic declarative models for `ContextSidebar` and `ThreadMinimap`.
//!
//! Any `ViewPlugin` (or shell-level surface such as `UnifiedFeed`) projects
//! `Vec<ContextSidebarPanelSpec>` once; all native frontends render the docked
//! right-edge pane identically with zero toolkit leakage into core or plugin logic.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::icons::IconId;
use crate::rich_text::RichTextSpan;

/// Default resizable width (logical px) of the `ContextSidebar` content pane.
pub const DEFAULT_CONTEXT_SIDEBAR_WIDTH: f32 = 280.0;
/// Minimum resizable width (logical px) of the `ContextSidebar` content pane.
pub const MIN_CONTEXT_SIDEBAR_WIDTH: f32 = 220.0;
/// Maximum resizable width (logical px) of the `ContextSidebar` content pane.
pub const MAX_CONTEXT_SIDEBAR_WIDTH: f32 = 520.0;
/// Fixed width (logical px) of the slim-rail slot (e.g. `ThreadMinimap`).
pub const CONTEXT_SIDEBAR_SLIM_RAIL_WIDTH: f32 = 52.0;
/// Default top/bottom split ratio when two content panels are stacked vertically.
pub const DEFAULT_CONTEXT_SIDEBAR_SPLIT_RATIO: f32 = 0.5;
/// Minimum split ratio for the top stacked content panel.
pub const MIN_CONTEXT_SIDEBAR_SPLIT_RATIO: f32 = 0.2;
/// Maximum split ratio for the top stacked content panel.
pub const MAX_CONTEXT_SIDEBAR_SPLIT_RATIO: f32 = 0.8;

/// Canonical panel ID for the cross-plugin `ThreadMinimap` slim rail.
pub const CONTEXT_PANEL_ID_MINIMAP: &str = "minimap";

/// Cheap `O(1)` capability summary describing which right-edge `ContextSidebar` surfaces
/// (`Info` content pane and/or `ThreadMinimap` slim rail) a tab offers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContextSidebarCapabilities {
    pub info_panel: bool,
    pub minimap_rail: bool,
}

impl ContextSidebarCapabilities {
    pub const NONE: Self = Self {
        info_panel: false,
        minimap_rail: false,
    };

    pub const MINIMAP_ONLY: Self = Self {
        info_panel: false,
        minimap_rail: true,
    };

    #[inline]
    pub const fn any(self) -> bool {
        self.info_panel || self.minimap_rail
    }
}

/// Layout slot a [`ContextSidebarPanelSpec`] occupies inside `ContextSidebar`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ContextSidebarSlot {
    /// Narrow fixed-width vertical strip (`~52px`, e.g. `ThreadMinimap`) that can dock
    /// side-by-side alongside the resizable content pane or stand alone.
    SlimRail,
    /// Resizable content pane (`220..520px`) supporting a top panel switcher and optional
    /// top/bottom vertical split.
    Content,
}

/// Semantic badge tone for a [`ContextInfoBadge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContextInfoTone {
    Accent,
    Success,
    Danger,
    Muted,
}

/// Compact badge rendered next to a [`ContextInfoPanelSpec`] title (e.g. `NSFW`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextInfoBadge {
    pub label: String,
    pub tone: ContextInfoTone,
}

/// Single key/value stat pill rendered in a [`ContextInfoPanelSpec`] header grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextInfoStat {
    pub label: String,
    pub value: String,
}

/// Rich-text section inside a [`ContextInfoPanelSpec`] (links carry target URL/route strings).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextInfoSection {
    pub heading: Option<String>,
    pub spans: Vec<RichTextSpan<String>>,
}

/// Collapsible accordion entry (e.g. a subreddit rule) inside a [`ContextInfoPanelSpec`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextInfoAccordion {
    pub id: String,
    pub title: String,
    pub body: Vec<RichTextSpan<String>>,
}

/// Declarative rich-info panel body (e.g. Reddit Subreddit Info).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContextInfoPanelSpec {
    pub title: String,
    pub subtitle: Option<String>,
    pub badge: Option<ContextInfoBadge>,
    pub stats: Vec<ContextInfoStat>,
    pub sections: Vec<ContextInfoSection>,
    pub accordions: Vec<ContextInfoAccordion>,
    pub is_loading: bool,
    pub error: Option<String>,
    pub refresh_action_id: Option<String>,
}

/// Single item marker projected into a [`MinimapSpec`].
#[derive(Debug, Clone, PartialEq)]
pub struct MinimapItem {
    pub item_key: u64,
    pub has_media: bool,
    pub is_search_match: bool,
    pub is_highlight: bool,
    /// Normalized density weight (`0.0..=1.0`) scaling subtle bar width (e.g. reply count/score).
    pub density: f32,
    /// Compact hover tooltip label (e.g. `"#42/210 · No.123456 · 5 replies"`).
    pub tooltip: String,
}

impl MinimapItem {
    /// Formats a compact hover tooltip label (`"#<idx+1>/<total>"` or `"#<idx+1>/<total> · <preview>"`).
    pub fn format_tooltip(idx: usize, total: usize, preview: &str) -> String {
        let trimmed = preview.trim();
        if trimmed.is_empty() {
            format!("#{}/{total}", idx + 1)
        } else {
            let short: String = trimmed.chars().take(40).collect();
            format!("#{}/{total} · {short}", idx + 1)
        }
    }
}

/// Declarative `ThreadMinimap` projection for any `VirtualStream`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MinimapSpec {
    pub total_items: usize,
    pub focused_index: Option<usize>,
    /// Start of the visible viewport band (`0.0..=1.0`).
    pub viewport_start_ratio: f32,
    /// End of the visible viewport band (`0.0..=1.0`).
    pub viewport_end_ratio: f32,
    /// Optional index of the first unread item (e.g. Chan threads).
    pub unread_start_index: Option<usize>,
    pub items: Arc<[MinimapItem]>,
}

impl MinimapSpec {
    /// Resolves effective stream content height, preferring measured `content_h` (`> 1.0`)
    /// and falling back to `total * avg_item_h`, always clamped to at least `viewport_h`.
    pub fn effective_content_height(
        total: usize,
        viewport_h: f32,
        content_h: f32,
        avg_item_h: f32,
    ) -> f32 {
        let min_h = if viewport_h.is_finite() {
            viewport_h.max(1.0)
        } else {
            1.0
        };
        if content_h.is_finite() && content_h > 1.0 {
            content_h.max(min_h)
        } else {
            (total as f32 * avg_item_h.max(1.0)).max(min_h)
        }
    }

    /// Builds a [`MinimapSpec`] from a stream's items and real/estimated scroll geometry.
    ///
    /// Uses real `content_h` whenever measured (`> 1.0`), falling back to `total * avg_item_h`.
    /// The viewport band always reflects `scroll_y` / `viewport_h` / `effective_content_h`
    /// truthfully so mouse-wheel scrolling is never snapped back to `focused_index`.
    pub fn from_stream_items(
        items: impl Into<Arc<[MinimapItem]>>,
        focused_index: Option<usize>,
        scroll_y: f32,
        viewport_h: f32,
        content_h: f32,
        avg_item_h: f32,
        unread_start_index: Option<usize>,
    ) -> Self {
        let items = items.into();
        let total = items.len();
        let effective_content_h =
            Self::effective_content_height(total, viewport_h, content_h, avg_item_h);
        let (vp_start, vp_end) = Self::viewport_ratios(scroll_y, viewport_h, effective_content_h);
        let focused = if total == 0 {
            None
        } else {
            focused_index.map(|i| i.min(total - 1))
        };
        Self {
            total_items: total,
            focused_index: focused,
            viewport_start_ratio: vp_start,
            viewport_end_ratio: vp_end,
            unread_start_index,
            items,
        }
    }

    /// Overrides the pixel-derived viewport band with exact item-index-space ratios
    /// (`VirtualStream::effective_viewport_index_ratios`) when present and finite, so the minimap
    /// viewport rectangle aligns 1:1 with item-index-plotted ticks and the focused-post bar
    /// even when cards have variable heights.
    pub fn with_viewport_index_ratios(mut self, ratios: Option<(f32, f32)>) -> Self {
        if let Some((s, e)) = ratios
            && s.is_finite()
            && e.is_finite()
        {
            let start = s.clamp(0.0, 1.0);
            let end = e.clamp(start, 1.0);
            self.viewport_start_ratio = start;
            self.viewport_end_ratio = end;
        }
        self
    }

    /// Computes normalized `(start, end)` viewport band ratios from stream scroll geometry.
    ///
    /// Clamps `scroll_y` into `[0.0, (content_h - viewport_h).max(0.0)]` so bottom-snap
    /// sentinels (e.g. `1_000_000.0` from `navigate_bottom` / `SnapEnd`) render the true bottom
    /// viewport band `[1.0 - viewport_h / content_h, 1.0]` rather than collapsing to `(1.0, 1.0)`.
    pub fn viewport_ratios(scroll_y: f32, viewport_h: f32, content_h: f32) -> (f32, f32) {
        if !content_h.is_finite() || content_h <= 1.0 || !viewport_h.is_finite() || viewport_h <= 0.0
        {
            return (0.0, 1.0);
        }
        let max_scroll = (content_h - viewport_h).max(0.0);
        let sy = if scroll_y.is_finite() {
            scroll_y.clamp(0.0, max_scroll)
        } else {
            0.0
        };
        let start = (sy / content_h).clamp(0.0, 1.0);
        let end = ((sy + viewport_h) / content_h).clamp(start, 1.0);
        (start, end)
    }

    /// Computes track-local `(y_offset, height)` in pixels for the viewport highlight band,
    /// enforcing `min_band_h` while clamping `y_offset` so the band never overflows `track_h`.
    pub fn viewport_band_px(&self, track_h: f32, min_band_h: f32) -> (f32, f32) {
        let h = if track_h.is_finite() {
            track_h.max(0.0)
        } else {
            0.0
        };
        let y0_raw = self.viewport_start_ratio.clamp(0.0, 1.0) * h;
        let y1 = self.viewport_end_ratio.clamp(0.0, 1.0) * h;
        let band_h = (y1 - y0_raw).max(min_band_h).min(h);
        let y0 = y0_raw.min((h - band_h).max(0.0));
        (y0, band_h)
    }

    /// Computes track-local `(slot_top_y, slot_height)` in pixels for item `idx` (`0..total`)
    /// in `[i / total, (i + 1) / total]` bin space, centered inside its bin and clamped to
    /// `[0.0, track_h]`.
    pub fn item_slot_px(idx: usize, total: usize, track_h: f32) -> (f32, f32) {
        if total == 0 || !track_h.is_finite() || track_h <= 0.0 {
            return (0.0, 0.0);
        }
        let h = track_h.max(0.0);
        let clamped_idx = idx.min(total - 1);
        let bin_h = h / total as f32;
        let bin_top = (clamped_idx as f32 / total as f32) * h;
        let slot_h = bin_h.clamp(1.5, 6.0).min(h);
        let center = bin_top + bin_h * 0.5;
        let top = (center - slot_h * 0.5).clamp(0.0, (h - slot_h).max(0.0));
        (top, slot_h)
    }

    /// Computes track-local center Y in pixels for item `idx` (`0..total`) in
    /// `[i / total, (i + 1) / total]` bin space.
    pub fn item_center_y(idx: usize, total: usize, track_h: f32) -> f32 {
        if total == 0 || !track_h.is_finite() || track_h <= 0.0 {
            return 0.0;
        }
        let clamped_idx = idx.min(total - 1);
        (((clamped_idx as f32) + 0.5) / total as f32) * track_h
    }

    /// Computes track-local top Y in pixels for a horizontal indicator bar of height `bar_h`
    /// centered on `center_y`, clamped to `[0.0, (track_h - bar_h).max(0.0)]`.
    pub fn centered_bar_y(center_y: f32, bar_h: f32, track_h: f32) -> f32 {
        if !track_h.is_finite() || track_h <= 0.0 {
            return 0.0;
        }
        let h = track_h.max(0.0);
        let bh = if bar_h.is_finite() { bar_h.max(0.0) } else { 0.0 };
        let cy = if center_y.is_finite() { center_y } else { 0.0 };
        (cy - bh * 0.5).clamp(0.0, (h - bh).max(0.0))
    }

    /// Maps a normalized vertical pointer ratio (`0.0..=1.0`) to an item index in `0..total`
    /// using `[i / total, (i + 1) / total]` bin space.
    pub fn index_for_ratio_with_len(ratio: f32, total: usize) -> Option<usize> {
        if total == 0 {
            return None;
        }
        let clamped = if ratio.is_finite() {
            ratio.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let max_idx = total.saturating_sub(1);
        Some(((clamped * total as f32).floor() as usize).min(max_idx))
    }

    /// Maps a normalized vertical pointer ratio (`0.0..=1.0`) to the corresponding item index.
    pub fn index_for_ratio(&self, ratio: f32) -> Option<usize> {
        Self::index_for_ratio_with_len(ratio, self.items.len())
    }

    /// Maps a normalized vertical pointer ratio (`0.0..=1.0`) to its [`MinimapItem`].
    pub fn item_for_ratio(&self, ratio: f32) -> Option<(usize, &MinimapItem)> {
        let idx = self.index_for_ratio(ratio)?;
        self.items.get(idx).map(|item| (idx, item))
    }
}

/// Declarative content body of a [`ContextSidebarPanelSpec`].
#[derive(Debug, Clone, PartialEq)]
pub enum ContextSidebarBody {
    Minimap(MinimapSpec),
    InfoCard(ContextInfoPanelSpec),
}

/// Toolkit-free specification of one contextual panel offered for the active tab.
#[derive(Debug, Clone, PartialEq)]
pub struct ContextSidebarPanelSpec {
    pub id: String,
    pub title: String,
    pub icon: IconId,
    pub slot: ContextSidebarSlot,
    pub body: ContextSidebarBody,
}

impl ContextSidebarPanelSpec {
    pub fn minimap(spec: MinimapSpec) -> Self {
        Self {
            id: CONTEXT_PANEL_ID_MINIMAP.to_string(),
            title: "Minimap".to_string(),
            icon: IconId::ChartColumn,
            slot: ContextSidebarSlot::SlimRail,
            body: ContextSidebarBody::Minimap(spec),
        }
    }

    pub fn info_card(
        id: impl Into<String>,
        title: impl Into<String>,
        icon: IconId,
        spec: ContextInfoPanelSpec,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            icon,
            slot: ContextSidebarSlot::Content,
            body: ContextSidebarBody::InfoCard(spec),
        }
    }
}

/// Interactive user actions emitted by the `ContextSidebar` UI across native frontends.
#[derive(Debug, Clone, PartialEq)]
pub enum ContextSidebarAction {
    ToggleOpen,
    SelectContentPanel(String),
    ToggleSplitPanel(String),
    ToggleSlimRail,
    SetContentWidth {
        width: f32,
        persist: bool,
    },
    ResetContentWidth,
    SetSplitRatio {
        ratio: f32,
        persist: bool,
    },
    MinimapSelectItem {
        item_key: u64,
    },
    MinimapScrubRatio(f32),
    ToggleAccordion {
        panel_id: String,
        accordion_id: String,
    },
    OpenLink {
        panel_id: String,
        target: String,
        background: bool,
    },
    RefreshPanel {
        panel_id: String,
        action_id: String,
    },
}

/// Clamps a `ContextSidebar` content pane width into `[MIN_CONTEXT_SIDEBAR_WIDTH, MAX_CONTEXT_SIDEBAR_WIDTH]`.
pub fn clamp_context_sidebar_width(width: f32) -> f32 {
    if !width.is_finite() {
        return DEFAULT_CONTEXT_SIDEBAR_WIDTH;
    }
    width.clamp(MIN_CONTEXT_SIDEBAR_WIDTH, MAX_CONTEXT_SIDEBAR_WIDTH)
}

/// Clamps a vertical split ratio into `[MIN_CONTEXT_SIDEBAR_SPLIT_RATIO, MAX_CONTEXT_SIDEBAR_SPLIT_RATIO]`.
pub fn clamp_context_sidebar_split_ratio(ratio: f32) -> f32 {
    if !ratio.is_finite() {
        return DEFAULT_CONTEXT_SIDEBAR_SPLIT_RATIO;
    }
    ratio.clamp(
        MIN_CONTEXT_SIDEBAR_SPLIT_RATIO,
        MAX_CONTEXT_SIDEBAR_SPLIT_RATIO,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimap_ratio_and_index_mapping_handles_edges_and_empty() {
        let empty = MinimapSpec::default();
        assert_eq!(empty.index_for_ratio(0.5), None);
        assert_eq!(MinimapSpec::viewport_ratios(0.0, 500.0, 0.0), (0.0, 1.0));
        assert_eq!(MinimapSpec::viewport_ratios(250.0, 500.0, 1000.0), (0.25, 0.75));
        // Bottom-snap sentinel (1_000_000.0) clamps to max_scroll so the bottom viewport band
        // preserves its true proportional height instead of collapsing to (1.0, 1.0).
        assert_eq!(
            MinimapSpec::viewport_ratios(1_000_000.0, 800.0, 3200.0),
            (0.75, 1.0)
        );
        // Short stream (content_h <= viewport_h) fills the entire track even with sentinel scroll_y.
        assert_eq!(
            MinimapSpec::viewport_ratios(1_000_000.0, 800.0, 400.0),
            (0.0, 1.0)
        );
        // Non-finite scroll_y / dimensions never produce NaN.
        assert_eq!(
            MinimapSpec::viewport_ratios(f32::NAN, 500.0, 1000.0),
            (0.0, 0.5)
        );
        assert_eq!(
            MinimapSpec::viewport_ratios(100.0, f32::NAN, 1000.0),
            (0.0, 1.0)
        );

        // Variable-height stream: 50 tall cards (400px = 20,000px) above 150 shorter cards
        // (120px = 18,000px). At scroll_y = 20,000px (viewing post #50..#56), pixel space would
        // wrongly place the viewport band at 0.526, while item-index space aligns with post #50 (0.25).
        let mut vs = crate::VirtualStream::<()>::new();
        let mut raw_bounds = Vec::with_capacity(200);
        let mut cursor = 0.0f32;
        for i in 0..200usize {
            let h = if i < 50 { 400.0 } else { 120.0 };
            raw_bounds.push((i, cursor, cursor + h));
            cursor += h;
        }
        vs.viewport_height = 800.0;
        vs.content_height = cursor;
        vs.scroll_y = 20_000.0;
        vs.update_viewport_index_ratios_from_bounds(&raw_bounds, cursor);
        let items: Vec<MinimapItem> = (0..200)
            .map(|i| MinimapItem {
                item_key: i as u64,
                has_media: false,
                is_search_match: false,
                is_highlight: false,
                density: 0.0,
                tooltip: String::new(),
            })
            .collect();
        let aligned = MinimapSpec::from_stream_items(
            items,
            Some(50),
            vs.scroll_y,
            vs.viewport_height,
            vs.content_height,
            140.0,
            None,
        )
        .with_viewport_index_ratios(vs.effective_viewport_index_ratios());
        assert!(
            (aligned.viewport_start_ratio - 0.25).abs() < 0.01,
            "viewport_start_ratio must align with item #50 (0.25), not pixel ratio (0.526), got {}",
            aligned.viewport_start_ratio
        );
        assert!(
            aligned.viewport_end_ratio > aligned.viewport_start_ratio
                && aligned.viewport_end_ratio < 0.31,
            "viewport_end_ratio should frame posts #50..#56 (~0.283), got {}",
            aligned.viewport_end_ratio
        );

        let spec = MinimapSpec {
            total_items: 4,
            focused_index: Some(1),
            viewport_start_ratio: 0.0,
            viewport_end_ratio: 0.5,
            unread_start_index: None,
            items: (0..4)
                .map(|i| MinimapItem {
                    item_key: (i + 1) as u64 * 10,
                    has_media: i % 2 == 0,
                    is_search_match: false,
                    is_highlight: i == 0,
                    density: 0.0,
                    tooltip: format!("#{}/4", i + 1),
                })
                .collect::<Vec<_>>()
                .into(),
        };
        assert_eq!(spec.index_for_ratio(-0.5), Some(0));
        assert_eq!(spec.index_for_ratio(0.0), Some(0));
        assert_eq!(spec.index_for_ratio(0.26), Some(1));
        assert_eq!(spec.index_for_ratio(0.99), Some(3));
        assert_eq!(spec.index_for_ratio(1.5), Some(3));
    }

    #[test]
    fn context_sidebar_clamp_helpers_reject_non_finite_values() {
        assert_eq!(clamp_context_sidebar_width(f32::NAN), DEFAULT_CONTEXT_SIDEBAR_WIDTH);
        assert_eq!(clamp_context_sidebar_width(10.0), MIN_CONTEXT_SIDEBAR_WIDTH);
        assert_eq!(clamp_context_sidebar_width(999.0), MAX_CONTEXT_SIDEBAR_WIDTH);
        assert_eq!(
            clamp_context_sidebar_split_ratio(f32::INFINITY),
            DEFAULT_CONTEXT_SIDEBAR_SPLIT_RATIO
        );
        assert_eq!(
            clamp_context_sidebar_split_ratio(0.05),
            MIN_CONTEXT_SIDEBAR_SPLIT_RATIO
        );
        assert_eq!(
            clamp_context_sidebar_split_ratio(0.95),
            MAX_CONTEXT_SIDEBAR_SPLIT_RATIO
        );
    }

    #[test]
    fn minimap_bin_space_hover_click_slot_and_focus_bar_are_consistent() {
        let track_h = 300.0f32;
        for total in [1usize, 2, 3, 4, 10] {
            let items: Vec<MinimapItem> = (0..total)
                .map(|i| MinimapItem {
                    item_key: i as u64 + 1,
                    has_media: false,
                    is_search_match: false,
                    is_highlight: false,
                    density: 0.0,
                    tooltip: format!("#{}/{total}", i + 1),
                })
                .collect();
            let spec = MinimapSpec {
                total_items: total,
                focused_index: Some(0),
                viewport_start_ratio: 0.0,
                viewport_end_ratio: 1.0 / total as f32,
                unread_start_index: None,
                items: items.into(),
            };

            // Hover tooltip index must always equal click/drag scrub target index (e.g. N=3, r=0.30).
            let mut vs = crate::VirtualStream::<()>::new();
            for ratio in [0.0f32, 0.15, 0.30, 0.49, 0.50, 0.66, 0.99, 1.0] {
                let hovered = spec.index_for_ratio(ratio).expect("non-empty minimap");
                let (clicked, _) = vs.scrub_minimap_ratio(ratio, total, 140.0);
                assert_eq!(
                    hovered, clicked,
                    "hover index ({hovered}) must equal click index ({clicked}) for total={total}, ratio={ratio}"
                );
            }

            // Every item's tick slot and focus-bar center must lie inside its bin [i/N, (i+1)/N].
            for idx in 0..total {
                let bin_top = (idx as f32 / total as f32) * track_h;
                let bin_bot = ((idx + 1) as f32 / total as f32) * track_h;
                let (slot_top, slot_h) = MinimapSpec::item_slot_px(idx, total, track_h);
                let center_y = MinimapSpec::item_center_y(idx, total, track_h);
                assert!(
                    center_y >= bin_top && center_y <= bin_bot,
                    "center_y={center_y} outside bin [{bin_top}, {bin_bot}] for idx={idx}, total={total}"
                );
                assert!(
                    slot_top >= 0.0 && slot_top + slot_h <= track_h + 0.01,
                    "slot [{slot_top}, {}] overflows track_h={track_h}",
                    slot_top + slot_h
                );
                let slot_mid = slot_top + slot_h * 0.5;
                assert!(
                    (slot_mid - center_y).abs() < 0.01,
                    "slot midpoint ({slot_mid}) must match item_center_y ({center_y})"
                );
            }
        }
    }

    #[test]
    fn viewport_index_band_auto_invalidates_on_scroll_and_updates_on_suppressed_scroll() {
        let mut vs = crate::VirtualStream::<()>::new();
        let heights = vec![400.0, 400.0, 120.0, 120.0, 120.0, 120.0];
        let mut raw_bounds = Vec::new();
        let mut cursor = 12.0f32;
        for (i, &h) in heights.iter().enumerate() {
            raw_bounds.push((i, cursor, cursor + h));
            cursor += h + 12.0;
        }
        vs.viewport_height = 300.0;
        vs.content_height = cursor;
        vs.scroll_y = 0.0;
        vs.update_viewport_index_ratios_from_bounds(&raw_bounds, cursor);
        assert!(vs.effective_viewport_index_ratios().is_some());

        // PartialEq must detect viewport_index_band changes.
        let mut vs_copy = vs.clone();
        vs_copy.viewport_index_band = None;
        assert_ne!(vs, vs_copy);

        // Mutating scroll_y without refreshing bounds must auto-invalidate the band (no freeze!).
        vs.scroll_y = 500.0;
        assert_eq!(vs.effective_viewport_index_ratios(), None);

        // on_scrolled with suppress_next_scroll_focus_clamp=true still refreshes the band.
        vs.suppress_next_scroll_focus_clamp = true;
        let outcome = vs.on_scrolled(
            crate::ScrollViewportMetrics {
                scroll_y: 820.0,
                viewport_y: 48.0,
                viewport_width: 900.0,
                viewport_height: 300.0,
                content_height: cursor,
            },
            &heights,
            12.0,
            12.0,
        );
        assert!(outcome.accepted);
        assert!(!outcome.focus_clamped);
        let (s, e) = vs
            .effective_viewport_index_ratios()
            .expect("suppressed on_scrolled must still refresh viewport_index_band");
        assert!(
            s > 0.30 && e > s,
            "refreshed band at scroll_y=820 should be past the two 400px cards, got ({s}, {e})"
        );

        // Programmatic scroll/scrub clears viewport_index_band while setting scroll_y; a subsequent
        // deadband on_scrolled report with matching metrics must still repopulate the band.
        vs.viewport_index_band = None;
        let deadband_outcome = vs.on_scrolled(
            crate::ScrollViewportMetrics {
                scroll_y: 820.0,
                viewport_y: 48.0,
                viewport_width: 900.0,
                viewport_height: 300.0,
                content_height: cursor,
            },
            &heights,
            12.0,
            12.0,
        );
        assert!(!deadband_outcome.accepted);
        let (ds, de) = vs
            .effective_viewport_index_ratios()
            .expect("deadband on_scrolled must repopulate an invalidated viewport_index_band");
        assert!((ds - s).abs() < 1e-5 && (de - e).abs() < 1e-5);
    }
}
