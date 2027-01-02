use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::palette::{CustomColors, PluginThemeOverride, resolve_theme_colors};

pub const DEFAULT_SETTINGS_WINDOW_WIDTH: f32 = 880.0;
pub const DEFAULT_SETTINGS_WINDOW_HEIGHT: f32 = 640.0;
pub const MIN_SETTINGS_WINDOW_WIDTH: f32 = 560.0;
pub const MIN_SETTINGS_WINDOW_HEIGHT: f32 = 420.0;
pub const DEFAULT_UI_SCALE: f32 = 1.0;
pub const MIN_UI_SCALE: f32 = 0.5;
pub const MAX_UI_SCALE: f32 = 2.5;
pub const UI_SCALE_STEP: f32 = 0.1;
pub const DEFAULT_UI_FONT_SIZE_PT: u16 = 13;
pub const MIN_UI_FONT_SIZE_PT: u16 = 9;
pub const MAX_UI_FONT_SIZE_PT: u16 = 24;
pub const DEFAULT_TAB_FONT_SIZE_PT: u16 = 12;
pub const MIN_TAB_FONT_SIZE_PT: u16 = 9;
pub const MAX_TAB_FONT_SIZE_PT: u16 = 22;
pub const DEFAULT_POST_FONT_SIZE_PT: u16 = 13;
pub const MIN_POST_FONT_SIZE_PT: u16 = 9;
pub const MAX_POST_FONT_SIZE_PT: u16 = 28;
pub const DEFAULT_MEDIA_WARM_BUDGET_MIB: u32 = 256;
pub const MIN_MEDIA_WARM_BUDGET_MIB: u32 = 32;
pub const MAX_MEDIA_WARM_BUDGET_MIB: u32 = 2048;
pub const MEDIA_WARM_BUDGET_STEP_MIB: i32 = 32;
pub const DEFAULT_THUMBNAIL_CACHE_BUDGET_MIB: u32 = 64;
pub const SETTINGS_BUNDLE_VERSION: u32 = 1;
pub const DEFAULT_SHELL_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64; rv:136.0) Gecko/20100101 Firefox/136.0";
pub const DEFAULT_EXTERNAL_PLAYER_COMMAND: &str = "";
pub const DEFAULT_YT_DLP_COMMAND: &str = "yt-dlp";

/// Normalizes an application-wide UI & font zoom factor into `[MIN_UI_SCALE, MAX_UI_SCALE]`
/// rounded to `0.05` precision (`1.0` fallback on non-finite values).
pub fn normalize_ui_scale(scale: f32) -> f32 {
    if !scale.is_finite() || scale <= 0.0 {
        DEFAULT_UI_SCALE
    } else {
        ((scale.clamp(MIN_UI_SCALE, MAX_UI_SCALE)) * 20.0).round() / 20.0
    }
}

/// Normalizes a general UI chrome font point size into `[MIN_UI_FONT_SIZE_PT, MAX_UI_FONT_SIZE_PT]`.
pub fn normalize_ui_font_size(size_pt: u16) -> u16 {
    if size_pt == 0 {
        DEFAULT_UI_FONT_SIZE_PT
    } else {
        size_pt.clamp(MIN_UI_FONT_SIZE_PT, MAX_UI_FONT_SIZE_PT)
    }
}

/// Returns the relative UI chrome typography multiplier (`normalize_ui_font_size(pt) / 13.0`).
pub fn ui_font_scale(pt: u16) -> f32 {
    f32::from(normalize_ui_font_size(pt)) / f32::from(DEFAULT_UI_FONT_SIZE_PT)
}

/// Normalizes a sidebar tab font point size into `[MIN_TAB_FONT_SIZE_PT, MAX_TAB_FONT_SIZE_PT]`.
pub fn normalize_tab_font_size(size_pt: u16) -> u16 {
    if size_pt == 0 {
        DEFAULT_TAB_FONT_SIZE_PT
    } else {
        size_pt.clamp(MIN_TAB_FONT_SIZE_PT, MAX_TAB_FONT_SIZE_PT)
    }
}

/// Normalizes a global post/card/note font point size into `[MIN_POST_FONT_SIZE_PT, MAX_POST_FONT_SIZE_PT]`
/// (`DEFAULT_POST_FONT_SIZE_PT` fallback on `0`).
pub fn normalize_post_font_size(pt: u16) -> u16 {
    if pt == 0 {
        DEFAULT_POST_FONT_SIZE_PT
    } else {
        pt.clamp(MIN_POST_FONT_SIZE_PT, MAX_POST_FONT_SIZE_PT)
    }
}

/// Returns the relative post typography multiplier (`normalize_post_font_size(pt) / 13.0`).
pub fn post_font_scale(pt: u16) -> f32 {
    f32::from(normalize_post_font_size(pt)) / f32::from(DEFAULT_POST_FONT_SIZE_PT)
}

/// Scales a base font size in points by `scale` (clamped to `[0.5, 3.0]`, falling back to `1.0`
/// on non-finite values), rounded to the nearest integer point with an `8.0pt` floor.
pub fn scaled_font_pt(base: f32, scale: f32) -> f32 {
    let clamped = if scale.is_finite() {
        scale.clamp(0.5, 3.0)
    } else {
        1.0
    };
    (base * clamped).round().max(8.0)
}

/// Normalizes a warm media residency budget (in MiB) into `[MIN_MEDIA_WARM_BUDGET_MIB, MAX_MEDIA_WARM_BUDGET_MIB]`.
pub fn normalize_media_warm_budget_mib(mib: u32) -> u32 {
    if mib == 0 {
        DEFAULT_MEDIA_WARM_BUDGET_MIB
    } else {
        mib.clamp(MIN_MEDIA_WARM_BUDGET_MIB, MAX_MEDIA_WARM_BUDGET_MIB)
    }
}

fn default_media_warm_budget_mib() -> u32 {
    DEFAULT_MEDIA_WARM_BUDGET_MIB
}

fn default_ui_scale() -> f32 {
    DEFAULT_UI_SCALE
}

fn default_ui_font_size() -> u16 {
    DEFAULT_UI_FONT_SIZE_PT
}

fn default_tab_font_size() -> u16 {
    DEFAULT_TAB_FONT_SIZE_PT
}

fn default_post_font_size() -> u16 {
    DEFAULT_POST_FONT_SIZE_PT
}

fn default_theme_name() -> String {
    "dark".to_string()
}

fn default_sidebar_width() -> f32 {
    250.0
}

fn default_context_sidebar_width() -> f32 {
    crate::context_sidebar::DEFAULT_CONTEXT_SIDEBAR_WIDTH
}

fn default_context_sidebar_split_ratio() -> f32 {
    crate::context_sidebar::DEFAULT_CONTEXT_SIDEBAR_SPLIT_RATIO
}

fn default_window_width() -> f32 {
    1280.0
}

fn default_window_height() -> f32 {
    840.0
}

fn default_settings_window_width() -> f32 {
    DEFAULT_SETTINGS_WINDOW_WIDTH
}

fn default_settings_window_height() -> f32 {
    DEFAULT_SETTINGS_WINDOW_HEIGHT
}

fn default_bundle_version() -> u32 {
    SETTINGS_BUNDLE_VERSION
}

fn default_true() -> bool {
    true
}

fn default_unified_feed_max_card_width() -> u32 {
    860
}

fn default_shell_user_agent() -> String {
    DEFAULT_SHELL_USER_AGENT.to_string()
}

fn default_external_player_command() -> String {
    DEFAULT_EXTERNAL_PLAYER_COMMAND.to_string()
}

fn default_yt_dlp_command() -> String {
    DEFAULT_YT_DLP_COMMAND.to_string()
}

fn default_hint_label_alphabet() -> String {
    crate::hint_mode::DEFAULT_HINT_LABEL_ALPHABET.to_string()
}

fn default_dockable_panel_width() -> f32 {
    420.0
}

fn default_dockable_panel_height() -> f32 {
    380.0
}

/// Persisted geometry and windowing preferences for a dockable/detachable auxiliary panel.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct DockablePanelPrefs {
    #[serde(default = "default_dockable_panel_width")]
    pub width: f32,
    #[serde(default = "default_dockable_panel_height")]
    pub height: f32,
    #[serde(default)]
    pub detached: bool,
    #[serde(default)]
    pub always_on_top: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detached_x: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detached_y: Option<f32>,
}

impl Default for DockablePanelPrefs {
    fn default() -> Self {
        Self {
            width: default_dockable_panel_width(),
            height: default_dockable_panel_height(),
            detached: false,
            always_on_top: false,
            x: None,
            y: None,
            detached_x: None,
            detached_y: None,
        }
    }
}

impl DockablePanelPrefs {
    pub fn normalized(mut self) -> Self {
        self.width = if self.width.is_finite() {
            self.width.clamp(240.0, 2400.0)
        } else {
            default_dockable_panel_width()
        };
        self.height = if self.height.is_finite() {
            self.height.clamp(160.0, 2000.0)
        } else {
            default_dockable_panel_height()
        };
        self.x = self.x.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 16384.0));
        self.y = self.y.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 16384.0));
        if self.x.is_none() || self.y.is_none() {
            self.x = None;
            self.y = None;
        }
        self.detached_x = self
            .detached_x
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(-16384.0, 32768.0));
        self.detached_y = self
            .detached_y
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(-16384.0, 32768.0));
        if self.detached_x.is_none() || self.detached_y.is_none() {
            self.detached_x = None;
            self.detached_y = None;
        }
        self
    }
}

/// Backend strategy for rendering expanded static images in [`ShellSettings`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageScalingMode {
    /// Resample static expanded images in a single `Lanczos3` pass to exact physical pixels
    /// (`fitted * scale_factor` or `1:1`) and slice outputs exceeding synchronous GPU upload
    /// limits into seamless edge-to-edge tiles.
    #[default]
    TiledCpu,
    /// Upload uncapped full-resolution RGBA handles directly to the GPU.
    DirectGpu,
}

impl ImageScalingMode {
    pub const ALL: &'static [Self] = &[Self::TiledCpu, Self::DirectGpu];

    pub fn id(self) -> &'static str {
        match self {
            Self::TiledCpu => "tiled_cpu",
            Self::DirectGpu => "direct_gpu",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::TiledCpu => "Tiled CPU (Lanczos3)",
            Self::DirectGpu => "Direct GPU (Uncapped)",
        }
    }
}

/// User-configurable rule governing how collapsed or demoted full-resolution media is retained or evicted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaResidencyPolicy {
    /// Demote collapsed or off-screen full-resolution media into a byte-weighted LRU budget.
    #[default]
    WarmLru,
    /// Evict full-resolution CPU buffers, GPU textures, and unpinned originals as soon as unpinned.
    EvictOnCollapse,
}

impl MediaResidencyPolicy {
    pub const ALL: &'static [Self] = &[Self::WarmLru, Self::EvictOnCollapse];

    pub fn id(self) -> &'static str {
        match self {
            Self::WarmLru => "warm_lru",
            Self::EvictOnCollapse => "evict_on_collapse",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::WarmLru => "Warm LRU Budget",
            Self::EvictOnCollapse => "Evict on Collapse",
        }
    }
}

/// Active pinning scope governing which expanded media items remain exempt from eviction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaPinScope {
    /// Pin only expanded media items currently mounted in an active visible viewport slice.
    #[default]
    ViewportVisible,
    /// Pin all expanded media items across active tabs even while scrolled off-screen.
    ActiveTabExpanded,
}

impl MediaPinScope {
    pub const ALL: &'static [Self] = &[Self::ViewportVisible, Self::ActiveTabExpanded];

    pub fn id(self) -> &'static str {
        match self {
            Self::ViewportVisible => "viewport_visible",
            Self::ActiveTabExpanded => "active_tab_expanded",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ViewportVisible => "Visible Viewport Only",
            Self::ActiveTabExpanded => "All Active-Tab Expanded",
        }
    }
}

/// Lifecycle role of an in-memory ephemeral media payload associated with a tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EphemeralMediaRole {
    /// Compact card or grid thumbnail kept resident while its owning tab remains open.
    #[default]
    Thumbnail,
    /// Full-resolution original payload eligible for demotion under [`MediaResidencyPolicy`] when unpinned.
    FullOriginal,
}

/// Resolved byte-budgeted media residency configuration derived from [`ShellSettings`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MediaResidencyConfig {
    pub policy: MediaResidencyPolicy,
    pub pin_scope: MediaPinScope,
    pub warm_budget_bytes: usize,
    pub thumbnail_budget_bytes: usize,
}

impl Default for MediaResidencyConfig {
    fn default() -> Self {
        Self {
            policy: MediaResidencyPolicy::WarmLru,
            pin_scope: MediaPinScope::ViewportVisible,
            warm_budget_bytes: (DEFAULT_MEDIA_WARM_BUDGET_MIB as usize) * 1024 * 1024,
            thumbnail_budget_bytes: (DEFAULT_THUMBNAIL_CACHE_BUDGET_MIB as usize) * 1024 * 1024,
        }
    }
}

impl MediaResidencyConfig {
    pub fn effective_warm_budget_bytes(self) -> usize {
        match self.policy {
            MediaResidencyPolicy::WarmLru => self.warm_budget_bytes,
            MediaResidencyPolicy::EvictOnCollapse => 0,
        }
    }
}

/// Visual background style for tab rows in the Tree Style Tab sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SidebarTabStyle {
    /// Transparent idle tab rows (highlighted with surface fill + accent border when active, hovered, dragged, or blinking).
    Minimal,
    /// Card-filled tab rows (`bg_card` fill with subtle border when idle, `bg_card_hover` + `accent` border when active).
    #[default]
    Filled,
}

impl SidebarTabStyle {
    pub const ALL: &'static [Self] = &[Self::Filled, Self::Minimal];

    pub fn id(self) -> &'static str {
        match self {
            Self::Minimal => "minimal",
            Self::Filled => "filled",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Minimal => "No Background",
            Self::Filled => "Colored Background",
        }
    }
}

/// Policy governing how keyboard `FocusStep` navigation (`j`/`k`, `h`/`l`, `[`/`]`, post-collapse
/// advance) aligns the newly focused stream item within the viewport.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusScrollAlignment {
    /// Minimal scroll to keep the focused post in view; tall posts align to their entering edge
    /// (top when stepping down with `j`, bottom when stepping up with `k`).
    #[default]
    NearestEdge,
    /// Do not scroll if the post is already fully visible; whenever scrolling is needed (off-screen
    /// in either direction or taller than the viewport), align the post's top to the viewport top.
    TopWhenScrolling,
    /// Unconditionally align the top of the focused post to the top of the viewport on every step.
    AlwaysTop,
}

impl FocusScrollAlignment {
    pub const ALL: [Self; 3] = [Self::NearestEdge, Self::TopWhenScrolling, Self::AlwaysTop];

    pub const fn id(self) -> &'static str {
        match self {
            Self::NearestEdge => "nearest_edge",
            Self::TopWhenScrolling => "top_when_scrolling",
            Self::AlwaysTop => "always_top",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::NearestEdge => "Nearest Edge",
            Self::TopWhenScrolling => "Top When Scrolling",
            Self::AlwaysTop => "Always Top",
        }
    }
}

/// Scrolling preferences shared across mouse-wheel/scrollbar and keyboard/navigation paths.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScrollPrefs {
    pub smooth_wheel: bool,
    pub smooth_keyboard: bool,
    #[serde(default)]
    pub focus_alignment: FocusScrollAlignment,
}

/// Global browser shell configuration persisted at `<config_dir>/shell.json`.
/// Global preference controlling how post timestamps are formatted across `ChanPlugin`, `XPlugin`,
/// and `UnifiedFeed` cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TimestampDisplayMode {
    /// Display every post timestamp in the user's system local time zone (`YYYY-MM-DD HH:MM:SS`).
    #[default]
    SystemTime,
    /// Display relative elapsed time for recent posts (`< 24h`) and static system local time zone
    /// (`YYYY-MM-DD HH:MM`) for older posts.
    RelativeRecent,
    /// Always display relative elapsed time (`just now`, `5m ago`, `2h ago`, `3d ago`, ...).
    Relative,
}

impl TimestampDisplayMode {
    pub const ALL: [Self; 3] = [Self::SystemTime, Self::RelativeRecent, Self::Relative];

    pub const fn id(self) -> &'static str {
        match self {
            Self::SystemTime => "system_time",
            Self::RelativeRecent => "relative_recent",
            Self::Relative => "relative",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::SystemTime => "System Time",
            Self::RelativeRecent => "Relative (< 24h), then System",
            Self::Relative => "Always Relative",
        }
    }
}

/// A user-defined short protocol alias mapping a prefix (such as `4`, `8`, `x`, or `r`)
/// to a base URL (or `{}`-templated URL) for fast address-bar and CLI navigation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortProtocolMapping {
    pub prefix: String,
    pub target: String,
}

const RESERVED_SHORT_PROTOCOLS: &[&str] = &[
    "http",
    "https",
    "scry",
    "note",
    "file",
    "about",
    "mailto",
    "javascript",
    "data",
];

/// Returns the default short protocol mappings (`4:`, `8:`, `x:`, `r:`, `hn:`).
pub fn default_short_protocols() -> Vec<ShortProtocolMapping> {
    vec![
        ShortProtocolMapping {
            prefix: "4".to_string(),
            target: "https://boards.4chan.org/".to_string(),
        },
        ShortProtocolMapping {
            prefix: "8".to_string(),
            target: "https://8chan.moe/".to_string(),
        },
        ShortProtocolMapping {
            prefix: "x".to_string(),
            target: "https://x.com/".to_string(),
        },
        ShortProtocolMapping {
            prefix: "r".to_string(),
            target: "https://www.reddit.com/".to_string(),
        },
        ShortProtocolMapping {
            prefix: "hn".to_string(),
            target: "https://news.ycombinator.com/".to_string(),
        },
    ]
}

/// Normalizes a short protocol prefix (strips trailing `:`, lowercases, validates characters,
/// and rejects reserved built-in schemes such as `http`, `https`, `scry`, and `note`).
pub fn normalize_short_protocol_prefix(raw: &str) -> Option<String> {
    let stripped = raw.trim().trim_end_matches(':').trim();
    if stripped.is_empty() {
        return None;
    }
    if !stripped
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'))
    {
        return None;
    }
    let lower = stripped.to_ascii_lowercase();
    if RESERVED_SHORT_PROTOCOLS.contains(&lower.as_str()) {
        return None;
    }
    Some(lower)
}

/// Normalizes and deduplicates a list of [`ShortProtocolMapping`] entries.
pub fn normalize_short_protocols(entries: Vec<ShortProtocolMapping>) -> Vec<ShortProtocolMapping> {
    let mut out: Vec<ShortProtocolMapping> = Vec::with_capacity(entries.len());
    for entry in entries {
        let Some(prefix) = normalize_short_protocol_prefix(&entry.prefix) else {
            continue;
        };
        let target: String = entry
            .target
            .chars()
            .filter(|&c| c != '\r' && c != '\n')
            .collect();
        let target = target.trim().to_string();
        if target.is_empty() {
            continue;
        }
        if let Some(existing) = out.iter_mut().find(|e| e.prefix == prefix) {
            existing.target = target;
        } else {
            out.push(ShortProtocolMapping { prefix, target });
        }
    }
    out
}

/// Expands a short protocol input such as `r:/r/rust`, `4:/g/`, `8:/v/`, or `x:rustlang`
/// using `protocols`. Returns `None` when `raw` does not match any configured prefix.
pub fn expand_short_protocol(raw: &str, protocols: &[ShortProtocolMapping]) -> Option<String> {
    let trimmed = raw.trim();
    let (raw_prefix, rest) = trimmed.split_once(':')?;
    // Never hijack full URI schemes with authority syntax (e.g. `x://trends`, `scry://settings`).
    if rest.starts_with("//") {
        return None;
    }
    let prefix = normalize_short_protocol_prefix(raw_prefix)?;
    let mapping = protocols
        .iter()
        .find(|p| p.prefix.eq_ignore_ascii_case(&prefix))?;
    let target = mapping.target.trim();
    if target.is_empty() {
        return None;
    }
    let rest_trimmed = rest.trim();
    if target.contains("{}") {
        return Some(target.replace("{}", rest_trimmed));
    }
    let base = target.trim_end_matches('/');
    let tail = rest_trimmed.trim_start_matches('/');
    if tail.is_empty() {
        Some(format!("{base}/"))
    } else {
        Some(format!("{base}/{tail}"))
    }
}

/// Formats short protocol mappings as editable `prefix: = target` lines.
pub fn format_short_protocols_text(protocols: &[ShortProtocolMapping]) -> String {
    protocols
        .iter()
        .map(|p| format!("{}: = {}", p.prefix, p.target))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Parses multiline `prefix: = target` (or `prefix = target`) text into normalized
/// [`ShortProtocolMapping`] entries, ignoring blank lines and `#` comments.
pub fn parse_short_protocols_text(input: &str) -> Result<Vec<ShortProtocolMapping>, String> {
    let mut parsed = Vec::new();
    for (idx, line) in input.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let line_no = idx + 1;
        let Some((lhs, rhs)) = trimmed.split_once('=') else {
            return Err(format!(
                "Line {line_no}: expected `prefix: = https://example.com/`"
            ));
        };
        let Some(prefix) = normalize_short_protocol_prefix(lhs) else {
            return Err(format!(
                "Line {line_no}: invalid or reserved protocol prefix `{}`",
                lhs.trim()
            ));
        };
        let target = rhs.trim();
        if target.is_empty() {
            return Err(format!(
                "Line {line_no}: target URL for `{prefix}:` cannot be empty"
            ));
        }
        parsed.push(ShortProtocolMapping {
            prefix,
            target: target.to_string(),
        });
    }
    Ok(normalize_short_protocols(parsed))
}

pub const DEFAULT_ROLLING_MAX_AGE_DAYS: u32 = 30;
pub const DEFAULT_ROLLING_MAX_SIZE_MIB: u32 = 2048;

fn default_rolling_max_age_days() -> u32 {
    DEFAULT_ROLLING_MAX_AGE_DAYS
}

fn default_rolling_max_size_mib() -> u32 {
    DEFAULT_ROLLING_MAX_SIZE_MIB
}

/// User-selected local persistence rule for normal (non-private) tabs across two-tier
/// `RollingCache` + `ThreadArchive` stores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RetentionPolicy {
    /// Save visited streams to bounded `RollingCache` and keep explicitly archived threads
    /// permanently in `ThreadArchive`.
    #[default]
    RollingWithArchived,
    /// Permanently archive every visited thread and stream into `ThreadArchive`.
    ArchiveEverything,
    /// Do not retain normal browsing in `RollingCache`; persist only explicitly archived threads.
    ArchivedOnly,
}

impl RetentionPolicy {
    pub const ALL: [Self; 3] = [
        Self::RollingWithArchived,
        Self::ArchiveEverything,
        Self::ArchivedOnly,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::RollingWithArchived => "Rolling Cache + Archived",
            Self::ArchiveEverything => "Archive Everything",
            Self::ArchivedOnly => "Archived Only",
        }
    }

    /// Returns `true` when unarchived browsing writes to the bounded `RollingCache` tier.
    pub fn persists_rolling(self) -> bool {
        matches!(self, Self::RollingWithArchived)
    }

    /// Returns `true` when every visited thread is persisted directly into permanent `ThreadArchive`.
    pub fn archives_all_visited(self) -> bool {
        matches!(self, Self::ArchiveEverything)
    }

    /// Backwards-compatible alias for `persists_rolling() || archives_all_visited()`.
    pub fn persists_unpinned(self) -> bool {
        !matches!(self, Self::ArchivedOnly)
    }

    /// Backwards-compatible alias for `archives_all_visited()`.
    pub fn pins_all_ingested(self) -> bool {
        self.archives_all_visited()
    }
}

/// Global or per-plugin local persistence, `RollingCache` eviction budget, and `FullMediaArchive`
/// default settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveSettings {
    #[serde(default)]
    pub retention_policy: RetentionPolicy,
    /// Maximum age in days for `RollingCache` entries (`0` = unlimited).
    #[serde(default = "default_rolling_max_age_days")]
    pub rolling_max_age_days: u32,
    /// Maximum disk budget in MiB for `RollingCache` entries (`0` = unlimited).
    #[serde(default = "default_rolling_max_size_mib")]
    pub rolling_max_size_mib: u32,
    /// When `true`, 1-click `Archive` also downloads all original full-resolution media into a
    /// `FullMediaArchive`.
    #[serde(default)]
    pub archive_full_media_by_default: bool,
}

impl Default for ArchiveSettings {
    fn default() -> Self {
        Self {
            retention_policy: RetentionPolicy::default(),
            rolling_max_age_days: DEFAULT_ROLLING_MAX_AGE_DAYS,
            rolling_max_size_mib: DEFAULT_ROLLING_MAX_SIZE_MIB,
            archive_full_media_by_default: false,
        }
    }
}

impl ArchiveSettings {
    pub fn rolling_max_size_bytes(self) -> u64 {
        u64::from(self.rolling_max_size_mib) * 1024 * 1024
    }

    pub fn rolling_max_age_secs(self) -> u64 {
        u64::from(self.rolling_max_age_days) * 86_400
    }
}

/// Per-plugin override for [`ArchiveSettings`] stored in `ShellSettings::plugin_archives` or
/// plugin-local config.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginArchiveOverride {
    #[serde(default = "default_true")]
    pub inherit_global: bool,
    #[serde(default)]
    pub settings: ArchiveSettings,
}

impl Default for PluginArchiveOverride {
    fn default() -> Self {
        Self {
            inherit_global: true,
            settings: ArchiveSettings::default(),
        }
    }
}

impl PluginArchiveOverride {
    pub fn inherited() -> Self {
        Self::default()
    }

    pub fn custom(settings: ArchiveSettings) -> Self {
        Self {
            inherit_global: false,
            settings,
        }
    }

    pub fn resolve(self, global: ArchiveSettings) -> ArchiveSettings {
        if self.inherit_global {
            global
        } else {
            self.settings
        }
    }
}

const fn default_card_layout_width_mode() -> crate::virtual_stream::CardWidthMode {
    crate::virtual_stream::CardWidthMode::Tight
}

const fn default_card_layout_max_width() -> u32 {
    0
}

/// Global default card width and gallery/catalog layout settings stored in [`ShellSettings::card_layout`].
///
/// Plugins inherit these defaults unless their per-plugin [`PluginCardLayoutOverride`] sets
/// `inherit_global = false`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardLayoutSettings {
    #[serde(default = "default_card_layout_width_mode")]
    pub card_width_mode: crate::virtual_stream::CardWidthMode,
    /// Maximum/fixed post card width in logical pixels (`0` = unlimited, otherwise `>= 240`).
    #[serde(default = "default_card_layout_max_width")]
    pub max_card_width: u32,
    #[serde(default)]
    pub gallery_layout_mode: crate::catalog::GalleryLayoutMode,
    #[serde(default)]
    pub catalog_navigation_mode: crate::catalog::CatalogNavigationMode,
}

impl Default for CardLayoutSettings {
    fn default() -> Self {
        Self {
            card_width_mode: default_card_layout_width_mode(),
            max_card_width: default_card_layout_max_width(),
            gallery_layout_mode: crate::catalog::GalleryLayoutMode::Tight,
            catalog_navigation_mode: crate::catalog::CatalogNavigationMode::Linear,
        }
    }
}

impl CardLayoutSettings {
    pub fn normalized(mut self) -> Self {
        if self.max_card_width != 0 {
            self.max_card_width = self.max_card_width.max(240);
        }
        self
    }
}

/// Per-plugin override for [`CardLayoutSettings`], mirroring [`PluginArchiveOverride`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginCardLayoutOverride {
    #[serde(default = "default_true")]
    pub inherit_global: bool,
    #[serde(default)]
    pub settings: CardLayoutSettings,
}

impl Default for PluginCardLayoutOverride {
    fn default() -> Self {
        Self {
            inherit_global: true,
            settings: CardLayoutSettings::default(),
        }
    }
}

impl PluginCardLayoutOverride {
    pub fn inherited() -> Self {
        Self::default()
    }

    pub fn custom(settings: CardLayoutSettings) -> Self {
        Self {
            inherit_global: false,
            settings: settings.normalized(),
        }
    }

    pub fn resolve(self, global: CardLayoutSettings) -> CardLayoutSettings {
        if self.inherit_global {
            global.normalized()
        } else {
            self.settings.normalized()
        }
    }
}

/// Opt-in desktop notification policy for background tab activity (`TabBadge` increments).
/// Notifications never fire from `PrivateTab`s or `PrivateWindow`s regardless of this setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopNotificationMode {
    #[default]
    Off,
    #[serde(alias = "highlights_only")]
    HighlightsAndWatched,
    AllUnread,
}

impl DesktopNotificationMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::HighlightsAndWatched, Self::AllUnread];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::HighlightsAndWatched => "Highlights & Watched",
            Self::AllUnread => "All Unread",
        }
    }
}

/// Global loading policy for inline YouTube and X `LinkEmbed` cards across stream plugins.
///
/// Defaults to [`LinkEmbedMode::ClickToLoad`] so browsing anonymous imageboards never leaks
/// reader IPs to third-party embed endpoints without explicit user consent. `PrivateTab`s always
/// downgrade [`LinkEmbedMode::AutoLoad`] to [`LinkEmbedMode::ClickToLoad`] via
/// [`Self::effective_for_privacy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkEmbedMode {
    /// Disable inline link embed cards entirely.
    Off,
    /// Render compact click-to-load stubs; fetch oEmbed metadata/thumbnails only on click.
    #[default]
    ClickToLoad,
    /// Automatically resolve inline link embeds for visible posts (downgraded to `ClickToLoad`
    /// in `PrivateTab`s).
    AutoLoad,
}

impl LinkEmbedMode {
    pub const ALL: &'static [Self] = &[Self::Off, Self::ClickToLoad, Self::AutoLoad];

    pub fn id(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::ClickToLoad => "click_to_load",
            Self::AutoLoad => "auto_load",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::ClickToLoad => "Click to Load",
            Self::AutoLoad => "Auto-Load",
        }
    }

    /// Returns the effective loading policy for a tab, always downgrading `AutoLoad` to
    /// `ClickToLoad` when `is_private` is `true` so `PrivateTab`s never issue automatic
    /// third-party embed requests.
    pub fn effective_for_privacy(self, is_private: bool) -> Self {
        if is_private && self == Self::AutoLoad {
            Self::ClickToLoad
        } else {
            self
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShellSettings {
    #[serde(default = "default_ui_scale")]
    pub ui_scale: f32,
    #[serde(default = "default_ui_font_size")]
    pub ui_font_size: u16,
    #[serde(default = "default_tab_font_size")]
    pub tab_font_size: u16,
    #[serde(default = "default_post_font_size")]
    pub post_font_size: u16,
    #[serde(default = "default_theme_name")]
    pub theme: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_colors: Option<CustomColors>,
    #[serde(default)]
    pub keep_sidebar_global_theme: bool,
    #[serde(default)]
    pub sidebar_tab_style: SidebarTabStyle,
    #[serde(default)]
    pub image_scaling_mode: ImageScalingMode,
    /// Global loading policy for inline YouTube and X `LinkEmbed` cards (`Off`, `ClickToLoad`
    /// default, or `AutoLoad`). `PrivateTab`s always downgrade `AutoLoad` to `ClickToLoad` with
    /// zero disk writes.
    #[serde(default)]
    pub link_embed_mode: LinkEmbedMode,
    #[serde(default)]
    pub timestamp_display_mode: TimestampDisplayMode,
    #[serde(default)]
    pub media_residency_policy: MediaResidencyPolicy,
    #[serde(default)]
    pub media_pin_scope: MediaPinScope,
    #[serde(default = "default_media_warm_budget_mib")]
    pub media_warm_budget_mib: u32,
    /// Whether discrete mouse-wheel notches and scrollbar rail clicks smoothly interpolate across
    /// frames. Disabled (`false`) by default for immediate 1:1 scrolling.
    #[serde(default)]
    pub smooth_wheel_scrolling: bool,
    /// Whether keyboard navigation (`j`/`k`, `d`/`u`, `Space`, `g g`/`G`), quote jumps, and
    /// search steps animate smoothly instead of snapping immediately. Disabled (`false`) by default.
    #[serde(default)]
    pub smooth_keyboard_scrolling: bool,
    /// How keyboard `FocusStep` navigation (`j`/`k`, `h`/`l`, `[`/`]`, post-collapse advance)
    /// aligns the focused post in the viewport. Defaults to [`FocusScrollAlignment::NearestEdge`].
    #[serde(default)]
    pub focus_scroll_alignment: FocusScrollAlignment,
    /// Whether hovering quote/parent links and reply backlink pills shows a transient floating
    /// `QuoteHoverPreview` card. Enabled (`true`) by default.
    #[serde(default = "default_true")]
    pub quote_hover_preview: bool,
    /// Whether the right-edge thumbnail filmstrip inside `MediaLightbox` is shown when viewing
    /// multi-item media streams. Enabled (`true`) by default.
    #[serde(default = "default_true")]
    pub lightbox_filmstrip_open: bool,
    #[serde(default)]
    pub plugin_themes: HashMap<String, PluginThemeOverride>,
    #[serde(default)]
    pub shell_keybinds: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub stream_keybinds: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub plugin_keybinds: HashMap<String, HashMap<String, Vec<String>>>,
    #[serde(default)]
    pub plugin_order: Vec<String>,
    #[serde(default)]
    pub disabled_plugins: Vec<String>,
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: f32,
    #[serde(default)]
    pub context_sidebar_open: bool,
    #[serde(default = "default_context_sidebar_width")]
    pub context_sidebar_width: f32,
    #[serde(default = "default_context_sidebar_split_ratio")]
    pub context_sidebar_split_ratio: f32,
    #[serde(default)]
    pub context_sidebar_slim_rail_open: bool,
    #[serde(default)]
    pub context_sidebar_panel_prefs: HashMap<String, String>,
    #[serde(default = "default_window_width")]
    pub window_width: f32,
    #[serde(default = "default_window_height")]
    pub window_height: f32,
    #[serde(default = "default_settings_window_width")]
    pub settings_window_width: f32,
    #[serde(default = "default_settings_window_height")]
    pub settings_window_height: f32,
    #[serde(default)]
    pub dockable_panels: HashMap<String, DockablePanelPrefs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_browser_command: Option<String>,
    #[serde(default = "default_external_player_command")]
    pub external_player_command: String,
    #[serde(default = "default_yt_dlp_command")]
    pub yt_dlp_command: String,
    #[serde(default = "default_shell_user_agent")]
    pub default_user_agent: String,
    #[serde(default)]
    pub use_account_cookies_in_private_tabs: bool,
    #[serde(default)]
    pub cookie_import_source: crate::cookie::CookieImportSource,
    /// Global and per-plugin network proxy routing policy (`System`, `Direct`, or `Manual`).
    #[serde(default)]
    pub network_proxy: crate::proxy::NetworkProxySettings,
    #[serde(default = "default_true")]
    pub unified_feed_newest_first: bool,
    /// Global default card width mode, max/fixed post card width, and gallery/catalog card layout
    /// inherited by all plugins unless overridden per-plugin.
    #[serde(default)]
    pub card_layout: CardLayoutSettings,
    /// Explicit card width mode for `UnifiedFeed` containers (`None` = `Auto`, inheriting the
    /// preferred card width mode of participating plugins in the container).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unified_feed_card_width_mode: Option<crate::virtual_stream::CardWidthMode>,
    /// Maximum card width in logical pixels (`320..=2400`) when `unified_feed_card_width_mode`
    /// is explicitly set to `Tight` or `Fixed`.
    #[serde(default = "default_unified_feed_max_card_width")]
    pub unified_feed_max_card_width: u32,
    /// Whether `UnifiedFeed` filters to media-bearing items only (`i` / `🖼 Media Only` toggle).
    #[serde(default)]
    pub unified_feed_media_only: bool,
    /// Client-side keyword / `#hashtag` / `@handle` / `/regex/flags` filter rules applied to
    /// cross-plugin `UnifiedFeed` containers (`Hide` or `CollapseStub`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unified_feed_filter_rules: Vec<crate::feed::FeedFilterRule>,
    /// Whether offscreen screenshots save PNG files to disk (automatically suppressed on `PrivateTab`s).
    #[serde(default = "default_true")]
    pub screenshot_save_to_disk: bool,
    /// Whether offscreen screenshots copy RGBA pixels to the clipboard.
    #[serde(default = "default_true")]
    pub screenshot_copy_to_clipboard: bool,
    /// Custom global directory override for `HardPath` screenshot storage and fallback for unarchived
    /// streams (defaults to `<Pictures>/<app_id>/` on standard OS profiles, or `<data_dir>/screenshots/`
    /// in portable / sandboxed profiles or when no OS Pictures directory is available).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screenshots_directory_override: Option<PathBuf>,
    /// Destination directory rule (`HardPath` vs. `RelativeToArchive`).
    #[serde(default)]
    pub screenshot_storage_mode: crate::screenshot::ScreenshotStorageMode,
    /// Optional explicit render width override in logical pixels (`240..=4096`) for offscreen captures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screenshot_render_width: Option<u32>,
    /// Token-expanded filename templates for single-card, `StreamSelection`, and full-stream captures.
    #[serde(default)]
    pub screenshot_filename_config: crate::screenshot::ScreenshotFilenameConfig,
    /// User-defined short protocol aliases (`4:`, `8:`, `x:`, `r:` by default).
    #[serde(default = "default_short_protocols")]
    pub short_protocols: Vec<ShortProtocolMapping>,
    /// Global default `RetentionPolicy`, `RollingCache` eviction budgets, and `FullMediaArchive`
    /// preference inherited by `ChanPlugin`, `XPlugin`, and `RedditPlugin` unless overridden.
    #[serde(default)]
    pub archive: ArchiveSettings,
    /// Optional custom directory override for the shared app-wide `RollingCache` root
    /// (defaults to `<cache_dir>/rolling_cache/`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rolling_cache_dir_override: Option<PathBuf>,
    /// Optional custom directory override for user-exported `SavedMedia`
    /// (defaults to `<Downloads>/<app_id>/` on standard OS profiles, or `<data_dir>/saved_media/`
    /// when portable / sandboxed / unavailable).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_media_dir_override: Option<PathBuf>,
    /// Opt-in OS desktop notification mode for non-private background tab activity.
    #[serde(default)]
    pub desktop_notifications: DesktopNotificationMode,
    /// Whether to show a persistent host-OS `SystemTray` icon (`false` by default).
    #[serde(default)]
    pub tray_icon_enabled: bool,
    /// Whether closing the last browser window hides to `SystemTray` instead of exiting (`false` by default).
    #[serde(default)]
    pub close_to_tray: bool,
    /// Whether minimizing hides to `SystemTray` on platforms that report client minimize events (`false` by default).
    #[serde(default)]
    pub minimize_to_tray: bool,
    /// Configurable home-row-first alphabet used to generate prefix-free `HintLabel`s in
    /// `HintMode` (defaults to `foot` terminal's `"sadfjklewcmpgh"`).
    #[serde(default = "default_hint_label_alphabet")]
    pub hint_label_alphabet: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_config_dir: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_data_dir: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_session_file: Option<PathBuf>,
}

impl Default for ShellSettings {
    fn default() -> Self {
        Self {
            ui_scale: DEFAULT_UI_SCALE,
            ui_font_size: DEFAULT_UI_FONT_SIZE_PT,
            tab_font_size: DEFAULT_TAB_FONT_SIZE_PT,
            post_font_size: DEFAULT_POST_FONT_SIZE_PT,
            theme: default_theme_name(),
            custom_colors: None,
            keep_sidebar_global_theme: false,
            sidebar_tab_style: SidebarTabStyle::default(),
            image_scaling_mode: ImageScalingMode::default(),
            link_embed_mode: LinkEmbedMode::default(),
            timestamp_display_mode: TimestampDisplayMode::default(),
            media_residency_policy: MediaResidencyPolicy::default(),
            media_pin_scope: MediaPinScope::default(),
            media_warm_budget_mib: DEFAULT_MEDIA_WARM_BUDGET_MIB,
            smooth_wheel_scrolling: false,
            smooth_keyboard_scrolling: false,
            focus_scroll_alignment: FocusScrollAlignment::default(),
            quote_hover_preview: true,
            lightbox_filmstrip_open: true,
            plugin_themes: HashMap::new(),
            shell_keybinds: HashMap::new(),
            stream_keybinds: HashMap::new(),
            plugin_keybinds: HashMap::new(),
            plugin_order: Vec::new(),
            disabled_plugins: Vec::new(),
            sidebar_width: default_sidebar_width(),
            context_sidebar_open: false,
            context_sidebar_width: default_context_sidebar_width(),
            context_sidebar_split_ratio: default_context_sidebar_split_ratio(),
            context_sidebar_slim_rail_open: false,
            context_sidebar_panel_prefs: HashMap::new(),
            window_width: default_window_width(),
            window_height: default_window_height(),
            settings_window_width: default_settings_window_width(),
            settings_window_height: default_settings_window_height(),
            dockable_panels: HashMap::new(),
            fallback_browser_command: None,
            external_player_command: default_external_player_command(),
            yt_dlp_command: default_yt_dlp_command(),
            default_user_agent: default_shell_user_agent(),
            use_account_cookies_in_private_tabs: false,
            cookie_import_source: crate::cookie::CookieImportSource::Auto,
            network_proxy: crate::proxy::NetworkProxySettings::default(),
            unified_feed_newest_first: true,
            card_layout: CardLayoutSettings::default(),
            unified_feed_card_width_mode: None,
            unified_feed_max_card_width: default_unified_feed_max_card_width(),
            unified_feed_media_only: false,
            unified_feed_filter_rules: Vec::new(),
            screenshot_save_to_disk: true,
            screenshot_copy_to_clipboard: true,
            screenshots_directory_override: None,
            screenshot_storage_mode: crate::screenshot::ScreenshotStorageMode::default(),
            screenshot_render_width: None,
            screenshot_filename_config: crate::screenshot::ScreenshotFilenameConfig::default(),
            short_protocols: default_short_protocols(),
            archive: ArchiveSettings::default(),
            rolling_cache_dir_override: None,
            saved_media_dir_override: None,
            desktop_notifications: DesktopNotificationMode::Off,
            tray_icon_enabled: false,
            close_to_tray: false,
            minimize_to_tray: false,
            hint_label_alphabet: default_hint_label_alphabet(),
            custom_config_dir: None,
            custom_data_dir: None,
            custom_session_file: None,
        }
    }
}

impl ShellSettings {
    /// Returns the light/dark application icon variant matching this settings theme.
    pub fn app_icon_variant(&self) -> crate::AppIconVariant {
        crate::AppIconVariant::from_theme(&self.theme, self.custom_colors.as_ref())
    }

    pub fn normalized(mut self) -> Self {
        self.ui_scale = normalize_ui_scale(self.ui_scale);
        self.ui_font_size = normalize_ui_font_size(self.ui_font_size);
        self.tab_font_size = normalize_tab_font_size(self.tab_font_size);
        self.post_font_size = normalize_post_font_size(self.post_font_size);
        self.sidebar_width = self.sidebar_width.clamp(140.0, 700.0);
        self.window_width = self.window_width.max(480.0);
        self.window_height = self.window_height.max(360.0);
        self.settings_window_width = self.settings_window_width.max(MIN_SETTINGS_WINDOW_WIDTH);
        self.settings_window_height = self.settings_window_height.max(MIN_SETTINGS_WINDOW_HEIGHT);
        self.media_warm_budget_mib = normalize_media_warm_budget_mib(self.media_warm_budget_mib);
        self.unified_feed_max_card_width = if self.unified_feed_max_card_width == 0 {
            default_unified_feed_max_card_width()
        } else {
            self.unified_feed_max_card_width.clamp(320, 2400)
        };
        self.screenshots_directory_override = self
            .screenshots_directory_override
            .take()
            .filter(|p| !p.as_os_str().is_empty());
        self.screenshot_render_width =
            crate::screenshot::normalize_screenshot_render_width(self.screenshot_render_width);
        self.screenshot_filename_config.normalize();
        self.short_protocols = normalize_short_protocols(std::mem::take(&mut self.short_protocols));
        let sanitized_ua: String = self
            .default_user_agent
            .chars()
            .filter(|&c| c != '\r' && c != '\n')
            .collect();
        let trimmed_ua = sanitized_ua.trim();
        self.default_user_agent = if trimmed_ua.is_empty() {
            default_shell_user_agent()
        } else {
            trimmed_ua.to_string()
        };
        let sanitized_player: String = self
            .external_player_command
            .chars()
            .filter(|&c| c != '\r' && c != '\n')
            .collect();
        self.external_player_command = sanitized_player.trim().to_string();
        let sanitized_ytdlp: String = self
            .yt_dlp_command
            .chars()
            .filter(|&c| c != '\r' && c != '\n')
            .collect();
        let trimmed_ytdlp = sanitized_ytdlp.trim();
        self.yt_dlp_command = if trimmed_ytdlp.is_empty() {
            default_yt_dlp_command()
        } else {
            trimmed_ytdlp.to_string()
        };
        for prefs in self.dockable_panels.values_mut() {
            *prefs = std::mem::take(prefs).normalized();
        }
        self.network_proxy = std::mem::take(&mut self.network_proxy).normalized();
        if self.close_to_tray || self.minimize_to_tray {
            self.tray_icon_enabled = true;
        }
        self.normalize_keybinds();
        self
    }

    /// Updates `tray_icon_enabled`, automatically disabling `close_to_tray` and `minimize_to_tray`
    /// when turned off.
    pub fn set_tray_icon_enabled(&mut self, enabled: bool) {
        self.tray_icon_enabled = enabled;
        if !enabled {
            self.close_to_tray = false;
            self.minimize_to_tray = false;
        }
    }

    /// Updates `close_to_tray`, automatically enabling `tray_icon_enabled` when turned on.
    pub fn set_close_to_tray(&mut self, enabled: bool) {
        self.close_to_tray = enabled;
        if enabled {
            self.tray_icon_enabled = true;
        }
    }

    /// Updates `minimize_to_tray`, automatically enabling `tray_icon_enabled` when turned on.
    pub fn set_minimize_to_tray(&mut self, enabled: bool) {
        self.minimize_to_tray = enabled;
        if enabled {
            self.tray_icon_enabled = true;
        }
    }

    /// Canonicalizes and deduplicates `shell_keybinds`, `stream_keybinds`, and `plugin_keybinds`
    /// sequences.
    pub fn normalize_keybinds(&mut self) {
        use crate::keybind::deduplicate_keybind_sequences;

        for seqs in self.shell_keybinds.values_mut() {
            *seqs = deduplicate_keybind_sequences(seqs);
        }
        for seqs in self.stream_keybinds.values_mut() {
            *seqs = deduplicate_keybind_sequences(seqs);
        }
        for plug_map in self.plugin_keybinds.values_mut() {
            for seqs in plug_map.values_mut() {
                *seqs = deduplicate_keybind_sequences(seqs);
            }
        }
        self.plugin_keybinds.retain(|_, m| !m.is_empty());
    }

    /// Resets `default_user_agent` to [`DEFAULT_SHELL_USER_AGENT`].
    pub fn reset_default_user_agent(&mut self) {
        self.default_user_agent = default_shell_user_agent();
    }

    /// Resets `network_proxy` to defaults (`System` global mode with no per-plugin overrides).
    pub fn reset_network_proxy(&mut self) {
        self.network_proxy = crate::proxy::NetworkProxySettings::default();
    }

    /// Resets `external_player_command` and `yt_dlp_command` to factory defaults.
    pub fn reset_external_playback_commands(&mut self) {
        self.external_player_command = default_external_player_command();
        self.yt_dlp_command = default_yt_dlp_command();
    }

    /// Steps `ui_scale` by `delta` (e.g. `+0.1` or `-0.1`), clamping to `[MIN_UI_SCALE, MAX_UI_SCALE]`
    /// at `0.1` increments.
    pub fn step_ui_scale(&mut self, delta: f32) -> f32 {
        let base = if self.ui_scale.is_finite() && self.ui_scale > 0.0 {
            self.ui_scale
        } else {
            DEFAULT_UI_SCALE
        };
        let stepped = ((base + delta).clamp(MIN_UI_SCALE, MAX_UI_SCALE) * 10.0).round() / 10.0;
        self.ui_scale = stepped;
        stepped
    }

    /// Resets `ui_scale` to [`DEFAULT_UI_SCALE`] (`1.0`).
    pub fn reset_ui_scale(&mut self) {
        self.ui_scale = DEFAULT_UI_SCALE;
    }

    /// Steps `ui_font_size` by `delta` points, clamping to `[MIN_UI_FONT_SIZE_PT, MAX_UI_FONT_SIZE_PT]`.
    pub fn step_ui_font_size(&mut self, delta: i16) -> u16 {
        let cur = i32::from(normalize_ui_font_size(self.ui_font_size));
        let stepped = (cur + i32::from(delta))
            .clamp(i32::from(MIN_UI_FONT_SIZE_PT), i32::from(MAX_UI_FONT_SIZE_PT))
            as u16;
        self.ui_font_size = stepped;
        stepped
    }

    /// Resets `ui_font_size` to [`DEFAULT_UI_FONT_SIZE_PT`] (`13`).
    pub fn reset_ui_font_size(&mut self) {
        self.ui_font_size = DEFAULT_UI_FONT_SIZE_PT;
    }

    /// Resolves the byte-budgeted [`MediaResidencyConfig`] for [`Self`].
    pub fn media_residency_config(&self) -> MediaResidencyConfig {
        let warm_mib = normalize_media_warm_budget_mib(self.media_warm_budget_mib);
        MediaResidencyConfig {
            policy: self.media_residency_policy,
            pin_scope: self.media_pin_scope,
            warm_budget_bytes: (warm_mib as usize).saturating_mul(1024 * 1024),
            thumbnail_budget_bytes: (DEFAULT_THUMBNAIL_CACHE_BUDGET_MIB as usize)
                .saturating_mul(1024 * 1024),
        }
    }

    /// Steps `media_warm_budget_mib` by `delta_mib`, clamping into
    /// `[MIN_MEDIA_WARM_BUDGET_MIB, MAX_MEDIA_WARM_BUDGET_MIB]`.
    pub fn step_media_warm_budget_mib(&mut self, delta_mib: i32) -> u32 {
        let cur = normalize_media_warm_budget_mib(self.media_warm_budget_mib) as i64;
        let next = (cur + i64::from(delta_mib)).clamp(
            i64::from(MIN_MEDIA_WARM_BUDGET_MIB),
            i64::from(MAX_MEDIA_WARM_BUDGET_MIB),
        ) as u32;
        self.media_warm_budget_mib = next;
        next
    }

    /// Resets media residency settings to defaults (`WarmLru`, `ViewportVisible`, `256 MiB`).
    pub fn reset_media_residency(&mut self) {
        self.media_residency_policy = MediaResidencyPolicy::default();
        self.media_pin_scope = MediaPinScope::default();
        self.media_warm_budget_mib = DEFAULT_MEDIA_WARM_BUDGET_MIB;
    }

    /// Steps `tab_font_size` by `delta` points, clamping to `[MIN_TAB_FONT_SIZE_PT, MAX_TAB_FONT_SIZE_PT]`.
    pub fn step_tab_font_size(&mut self, delta: i16) -> u16 {
        let cur = i32::from(normalize_tab_font_size(self.tab_font_size));
        let stepped = (cur + i32::from(delta))
            .clamp(i32::from(MIN_TAB_FONT_SIZE_PT), i32::from(MAX_TAB_FONT_SIZE_PT))
            as u16;
        self.tab_font_size = stepped;
        stepped
    }

    /// Resets `tab_font_size` to [`DEFAULT_TAB_FONT_SIZE_PT`] (`12`).
    pub fn reset_tab_font_size(&mut self) {
        self.tab_font_size = DEFAULT_TAB_FONT_SIZE_PT;
    }

    /// Expands `raw` against [`ShellSettings::short_protocols`] if its prefix matches.
    pub fn expand_short_protocol(&self, raw: &str) -> Option<String> {
        expand_short_protocol(raw, &self.short_protocols)
    }

    /// Returns the normalized global post/card/note font point size (`9..=28`, default `13`).
    pub fn effective_post_font_size(&self) -> u16 {
        normalize_post_font_size(self.post_font_size)
    }

    /// Returns the relative post typography multiplier (`effective_post_font_size() / 13.0`).
    pub fn effective_post_font_scale(&self) -> f32 {
        post_font_scale(self.post_font_size)
    }

    /// Steps `post_font_size` by `delta` points, clamping to `[MIN_POST_FONT_SIZE_PT, MAX_POST_FONT_SIZE_PT]`.
    pub fn step_post_font_size(&mut self, delta: i16) -> u16 {
        let cur = i32::from(normalize_post_font_size(self.post_font_size));
        let stepped = (cur + i32::from(delta))
            .clamp(i32::from(MIN_POST_FONT_SIZE_PT), i32::from(MAX_POST_FONT_SIZE_PT))
            as u16;
        self.post_font_size = stepped;
        stepped
    }

    /// Resets `post_font_size` to [`DEFAULT_POST_FONT_SIZE_PT`] (`13`).
    pub fn reset_post_font_size(&mut self) {
        self.post_font_size = DEFAULT_POST_FONT_SIZE_PT;
    }

    /// Resets `ui_scale`, `ui_font_size`, `tab_font_size`, and `post_font_size` to defaults.
    pub fn reset_display_and_typography(&mut self) {
        self.ui_scale = DEFAULT_UI_SCALE;
        self.ui_font_size = DEFAULT_UI_FONT_SIZE_PT;
        self.tab_font_size = DEFAULT_TAB_FONT_SIZE_PT;
        self.post_font_size = DEFAULT_POST_FONT_SIZE_PT;
    }

    /// Returns bundled [`ScrollPrefs`] reflecting `smooth_wheel_scrolling`,
    /// `smooth_keyboard_scrolling`, and `focus_scroll_alignment`.
    pub const fn scroll_prefs(&self) -> ScrollPrefs {
        ScrollPrefs {
            smooth_wheel: self.smooth_wheel_scrolling,
            smooth_keyboard: self.smooth_keyboard_scrolling,
            focus_alignment: self.focus_scroll_alignment,
        }
    }

    /// Returns a portable clone of `ShellSettings` with machine-local profile directory overrides
    /// and embedded `user:pass@` proxy credentials stripped for [`SettingsBundle`] export.
    pub fn for_portable_export(&self) -> Self {
        let mut copy = self.clone().normalized();
        copy.custom_config_dir = None;
        copy.custom_data_dir = None;
        copy.custom_session_file = None;
        copy.screenshots_directory_override = None;
        if matches!(
            copy.cookie_import_source,
            crate::cookie::CookieImportSource::CustomDir(_)
        ) {
            copy.cookie_import_source = crate::cookie::CookieImportSource::Auto;
        }
        copy.network_proxy.global.url =
            crate::proxy::strip_proxy_credentials(&copy.network_proxy.global.url);
        for policy in copy.network_proxy.plugin_overrides.values_mut() {
            policy.url = crate::proxy::strip_proxy_credentials(&policy.url);
        }
        copy
    }

    pub fn load_from(path: &Path) -> Option<Self> {
        let raw = std::fs::read_to_string(path).ok()?;
        let parsed: Self = serde_json::from_str(&raw).ok()?;
        Some(parsed.normalized())
    }

    pub fn to_json_pretty(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        use std::io::Write;
        use std::sync::atomic::{AtomicU64, Ordering};

        static SAVE_SEQ: AtomicU64 = AtomicU64::new(1);

        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = self.to_json_pretty()?;
        let seq = SAVE_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("shell.json");
        let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{pid}.{seq}"));

        let write_res = (|| -> Result<(), String> {
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let mut file = opts.open(&tmp_path).map_err(|e| e.to_string())?;
            file.write_all(json.as_bytes()).map_err(|e| e.to_string())?;
            file.flush().map_err(|e| e.to_string())?;
            let _ = file.sync_all();
            drop(file);

            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o600))
                    .map_err(|e| e.to_string())?;
            }

            std::fs::rename(&tmp_path, path).map_err(|e| e.to_string())?;
            Ok(())
        })();

        if write_res.is_err() {
            let _ = std::fs::remove_file(&tmp_path);
        }
        write_res
    }

    pub fn is_plugin_enabled(&self, plugin_id: &str) -> bool {
        !self.disabled_plugins.iter().any(|p| p == plugin_id)
    }

    pub fn set_plugin_enabled(&mut self, plugin_id: &str, enabled: bool) {
        if enabled {
            self.disabled_plugins.retain(|p| p != plugin_id);
        } else if !self.disabled_plugins.iter().any(|p| p == plugin_id) {
            self.disabled_plugins.push(plugin_id.to_string());
        }
    }

    /// Computes the deterministic priority order across `registered_ids`, honoring `self.plugin_order`
    /// first and appending any newly registered plugins in registration order.
    pub fn effective_plugin_order(&self, registered_ids: &[&str]) -> Vec<String> {
        let registered_set: HashSet<&str> = registered_ids.iter().copied().collect();
        let mut ordered = Vec::with_capacity(registered_ids.len());
        let mut seen = HashSet::new();

        for id in &self.plugin_order {
            if registered_set.contains(id.as_str()) && seen.insert(id.clone()) {
                ordered.push(id.clone());
            }
        }
        for &id in registered_ids {
            if seen.insert(id.to_string()) {
                ordered.push(id.to_string());
            }
        }
        ordered
    }

    pub fn move_plugin_priority(&mut self, registered_ids: &[&str], plugin_id: &str, up: bool) {
        let mut order = self.effective_plugin_order(registered_ids);
        if let Some(idx) = order.iter().position(|p| p == plugin_id) {
            if up && idx > 0 {
                order.swap(idx, idx - 1);
            } else if !up && idx + 1 < order.len() {
                order.swap(idx, idx + 1);
            }
        }
        self.plugin_order = order;
    }

    pub fn global_colors(&self) -> CustomColors {
        resolve_theme_colors(&self.theme, self.custom_colors.as_ref())
    }

    /// Resolves the content viewport colors for a window whose active tab belongs to `active_plugin`.
    pub fn resolve_content_colors(&self, active_plugin: Option<&str>) -> CustomColors {
        if let Some(pid) = active_plugin
            && let Some(ov) = self.plugin_themes.get(pid)
        {
            return ov.resolve_colors();
        }
        self.global_colors()
    }

    /// Resolves the sidebar & window chrome colors, honoring `keep_sidebar_global_theme`.
    pub fn resolve_chrome_colors(&self, active_plugin: Option<&str>) -> CustomColors {
        if self.keep_sidebar_global_theme {
            self.global_colors()
        } else {
            self.resolve_content_colors(active_plugin)
        }
    }

    /// Resolves the effective palette colors for `plugin_id`, applying any per-plugin theme
    /// override or falling back to the global shell theme.
    pub fn resolve_plugin_theme(&self, plugin_id: &str) -> CustomColors {
        self.resolve_content_colors(Some(plugin_id))
    }
}

/// Portable versioned configuration snapshot combining global [`ShellSettings`] and per-plugin
/// serialized settings while excluding credentials (`cookies.json`), open tab sessions, and archives.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingsBundle {
    #[serde(default = "default_bundle_version")]
    pub version: u32,
    #[serde(default)]
    pub shell: ShellSettings,
    #[serde(default)]
    pub plugins: HashMap<String, serde_json::Value>,
}

impl SettingsBundle {
    pub fn new(shell: ShellSettings, plugins: HashMap<String, serde_json::Value>) -> Self {
        Self {
            version: SETTINGS_BUNDLE_VERSION,
            shell: shell.normalized(),
            plugins,
        }
    }

    pub fn to_json_pretty(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| format!("Failed to serialize settings bundle: {e}"))
    }

    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let val: serde_json::Value =
            serde_json::from_str(raw).map_err(|e| format!("Invalid settings JSON: {e}"))?;
        if !val.is_object() {
            return Err("Invalid settings bundle: top-level JSON value must be an object".to_string());
        }
        let mut parsed: Self =
            serde_json::from_value(val).map_err(|e| format!("Invalid settings bundle schema: {e}"))?;
        parsed.shell = parsed.shell.normalized();
        Ok(parsed)
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        let json = self.to_json_pretty()?;
        write_atomic_0600_core(path, json.as_bytes())
    }

    pub fn load_from(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read settings bundle from {}: {e}", path.display()))?;
        Self::from_json_str(&raw)
    }
}

fn write_atomic_0600_core(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    static CORE_ATOMIC_SEQ: AtomicU64 = AtomicU64::new(1);

    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    if !parent.as_os_str().is_empty() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
    }
    let pid = std::process::id();
    let seq = CORE_ATOMIC_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("settings");
    let tmp_path = parent.join(format!(".{file_name}.scrytmp.{pid}.{seq}"));

    let mut open_opts = std::fs::OpenOptions::new();
    open_opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open_opts.mode(0o600);
    }

    let mut file = open_opts
        .open(&tmp_path)
        .map_err(|e| format!("Failed to create temp file {}: {e}", tmp_path.display()))?;
    if let Err(e) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!(
            "Failed to write settings bundle to {}: {e}",
            path.display()
        ));
    }
    drop(file);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o600))
        {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!(
                "Failed to set 0600 permissions on {}: {e}",
                tmp_path.display()
            ));
        }
    }

    if let Err(e) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!(
            "Failed to persist settings bundle to {}: {e}",
            path.display()
        ));
    }
    Ok(())
}

/// Serializable IPC payload sent from `scry <url>` / `scry-chan <url>` to an already-running
/// instance sharing the same `ShellProfile`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ExternalOpenRequest {
    pub urls: Vec<String>,
    pub new_window: bool,
    pub private_tab: bool,
    pub private_window: bool,
    pub background: bool,
    #[serde(default)]
    pub start_minimized: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_dir: Option<std::path::PathBuf>,
}

/// Returns `true` when `subcommand` is one of the top-level `AgentBridge` CLI subcommands
/// shared across multi-plugin `scry` and standalone binaries.
pub fn is_agent_bridge_cli_subcommand(subcommand: &str) -> bool {
    matches!(
        subcommand,
        "fetch" | "search" | "archive" | "save-media" | "tabs" | "open" | "mcp"
    )
}

impl ExternalOpenRequest {
    pub fn is_empty_default(&self) -> bool {
        self.urls.is_empty()
            && !self.new_window
            && !self.private_tab
            && !self.private_window
            && !self.start_minimized
    }
}

/// Extracts any `--profile-dir <DIR>` / `--profile-dir=<DIR>` options occurring before `--`,
/// returning `(profile_dir, remaining_args)`.
pub fn strip_profile_dir_args<I, S>(
    args: I,
) -> Result<(Option<std::path::PathBuf>, Vec<String>), String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let raw: Vec<String> = args.into_iter().map(|s| s.as_ref().to_string()).collect();
    let mut profile_dir: Option<std::path::PathBuf> = None;
    let mut rest = Vec::with_capacity(raw.len());
    let mut idx = 0;
    while idx < raw.len() {
        let arg = raw[idx].as_str();
        if arg == "--" {
            rest.extend_from_slice(&raw[idx..]);
            break;
        } else if arg == "--profile-dir" {
            let Some(val) = raw.get(idx + 1) else {
                return Err("Missing value for --profile-dir <DIR>".to_string());
            };
            if val.trim().is_empty() {
                return Err("Empty value for --profile-dir <DIR>".to_string());
            }
            profile_dir = Some(std::path::PathBuf::from(val));
            idx += 2;
            continue;
        } else if let Some(val) = arg.strip_prefix("--profile-dir=") {
            if val.trim().is_empty() {
                return Err("Empty value for --profile-dir=<DIR>".to_string());
            }
            profile_dir = Some(std::path::PathBuf::from(val));
            idx += 1;
            continue;
        }
        rest.push(raw[idx].clone());
        idx += 1;
    }
    Ok((profile_dir, rest))
}

/// Outcome of parsing CLI arguments for either a standalone single-plugin binary (`scry-chan`)
/// or the multi-plugin `scry` shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedShellCli {
    GuiLaunch(ExternalOpenRequest),
    ShellSubcommand {
        subcommand: String,
        args: Vec<String>,
    },
    PluginSubcommand {
        plugin_id: String,
        subcommand: String,
        args: Vec<String>,
    },
    Help,
    Version,
}

/// Parses command-line arguments (excluding `argv[0]`) for either:
/// - **Standalone mode** (`standalone_plugin = Some((plugin_id, subcommands))`), where top-level
///   `scry-chan <subcommand> ...` dispatches to that plugin and `scry-chan [flags] [url...]` opens the GUI; or
/// - **Multi-plugin mode** (`standalone_plugin = None`), where `scry <plugin_id> <subcommand> ...`
///   dispatches to the named plugin and `scry [flags] [url...]` opens the GUI.
pub fn parse_shell_cli_args<I, S>(
    args: I,
    standalone_plugin: Option<(&str, &[&str])>,
    multi_plugin_subcommands: &[(&str, &[&str])],
) -> Result<ParsedShellCli, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let (profile_dir, raw) = strip_profile_dir_args(args)?;
    if raw.is_empty() {
        return Ok(ParsedShellCli::GuiLaunch(ExternalOpenRequest {
            profile_dir,
            ..ExternalOpenRequest::default()
        }));
    }

    let first = raw[0].as_str();
    if matches!(first, "-h" | "--help" | "help") {
        return Ok(ParsedShellCli::Help);
    }
    if matches!(first, "-V" | "--version") {
        return Ok(ParsedShellCli::Version);
    }

    if let Some((plugin_id, subcommands)) = standalone_plugin {
        if subcommands.contains(&first) {
            return Ok(ParsedShellCli::PluginSubcommand {
                plugin_id: plugin_id.to_string(),
                subcommand: first.to_string(),
                args: raw[1..].to_vec(),
            });
        }
        if is_agent_bridge_cli_subcommand(first) {
            return Ok(ParsedShellCli::ShellSubcommand {
                subcommand: first.to_string(),
                args: raw[1..].to_vec(),
            });
        }
        if let Some(pos) = raw.iter().position(|a| subcommands.contains(&a.as_str()))
            && !raw[..pos].iter().any(|a| a == "--")
        {
            let mut combined = Vec::with_capacity(raw.len() - 1);
            combined.extend_from_slice(&raw[..pos]);
            combined.extend_from_slice(&raw[pos + 1..]);
            return Ok(ParsedShellCli::PluginSubcommand {
                plugin_id: plugin_id.to_string(),
                subcommand: raw[pos].clone(),
                args: combined,
            });
        }
    } else {
        if matches!(first, "import-cookies" | "download" | "screenshot")
            || is_agent_bridge_cli_subcommand(first)
        {
            return Ok(ParsedShellCli::ShellSubcommand {
                subcommand: first.to_string(),
                args: raw[1..].to_vec(),
            });
        }
        // Support both `scry <plugin_id> <subcommand> ...` and `scry plugin <plugin_id> <subcommand> ...`
        let (candidate_plugin, rest) = if first == "plugin" && raw.len() >= 3 {
            (raw[1].as_str(), &raw[2..])
        } else if raw.len() >= 2 {
            (first, &raw[1..])
        } else {
            ("", &[][..])
        };

        if let Some((_, known_subs)) = multi_plugin_subcommands
            .iter()
            .find(|(pid, _)| *pid == candidate_plugin)
        {
            let sub = rest.first().map(String::as_str).unwrap_or("");
            if known_subs.contains(&sub) || matches!(sub, "-h" | "--help" | "help") {
                return Ok(ParsedShellCli::PluginSubcommand {
                    plugin_id: candidate_plugin.to_string(),
                    subcommand: sub.to_string(),
                    args: rest.get(1..).unwrap_or(&[]).to_vec(),
                });
            }
            return Err(format!(
                "Unknown subcommand '{}' for plugin '{}'",
                sub, candidate_plugin
            ));
        }
    }

    let mut req = ExternalOpenRequest {
        profile_dir,
        ..ExternalOpenRequest::default()
    };
    let mut idx = 0;
    while idx < raw.len() {
        match raw[idx].as_str() {
            "-n" | "--new-window" => req.new_window = true,
            "--private-tab" => req.private_tab = true,
            "--private-window" | "--private" | "-p" => req.private_window = true,
            "--background" | "--bg" => req.background = true,
            "--start-minimized" => req.start_minimized = true,
            "--" => {
                for rem in &raw[idx + 1..] {
                    req.urls.push(rem.clone());
                }
                break;
            }
            flag if flag.starts_with('-') => {
                return Err(format!("Unknown option: {flag}"));
            }
            positional => {
                req.urls.push(positional.to_string());
            }
        }
        idx += 1;
    }

    Ok(ParsedShellCli::GuiLaunch(req))
}

/// Declarative CLI subcommand descriptor contributed by a plugin for help text and routing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginCliSubcommand {
    pub name: &'static str,
    pub args_synopsis: &'static str,
    pub summary: &'static str,
}

/// Formats standard shell CLI help text for either a standalone single-plugin binary
/// (`is_standalone == true`) or a multi-plugin shell binary (`is_standalone == false`).
pub fn format_shell_help(
    app_id: &str,
    app_name: &str,
    is_standalone: bool,
    plugins: &[(&str, &[PluginCliSubcommand])],
) -> String {
    let mut formatted_subs: Vec<(String, &str)> = Vec::new();
    if !is_standalone && !plugins.is_empty() {
        formatted_subs.push((
            format!(
                "{app_id} import-cookies [--from-browser [<BROWSER[:PROFILE]|DIR>]] [--file <FILE>] [--raw <INPUT>] [--domain <DOMAIN>] [<INPUT>]"
            ),
            "Import browser, file, or cURL cookies across all enabled plugins",
        ));
        if plugins
            .iter()
            .any(|(_, subs)| subs.iter().any(|s| s.name == "download"))
        {
            formatted_subs.push((
                format!("{app_id} download <URL> [ARGS...]"),
                "Archive a thread or post URL via the enabled plugin that claims <URL>",
            ));
        }
    }
    if !is_standalone
        && plugins
            .iter()
            .any(|(_, subs)| subs.iter().any(|s| s.name == "screenshot"))
    {
        formatted_subs.push((
            format!("{app_id} screenshot <URL> [OPTIONS]"),
            "Render a PNG screenshot of a stream URL routed to its claiming plugin",
        ));
    }
    for (plugin_id, subs) in plugins {
        for sub in *subs {
            let synopsis = sub.args_synopsis.trim();
            let cmd = if is_standalone {
                if synopsis.is_empty() {
                    format!("{app_id} {}", sub.name)
                } else {
                    format!("{app_id} {} {synopsis}", sub.name)
                }
            } else if synopsis.is_empty() {
                format!("{app_id} {plugin_id} {}", sub.name)
            } else {
                format!("{app_id} {plugin_id} {} {synopsis}", sub.name)
            };
            formatted_subs.push((cmd, sub.summary));
        }
    }

    let mut out = String::new();
    out.push_str(app_name);
    out.push_str("\n\nUSAGE:\n");
    out.push_str(&format!("    {app_id} [OPTIONS] [URL...]\n"));
    if !formatted_subs.is_empty() {
        if is_standalone {
            out.push_str(&format!("    {app_id} <SUBCOMMAND> [ARGS...]\n"));
        } else {
            out.push_str(&format!("    {app_id} <PLUGIN_ID> <SUBCOMMAND> [ARGS...]\n"));
        }
    }

    out.push_str(
        "\nOPTIONS:\n\
\x20   -n, --new-window          Open URLs (or a blank tab) in a new browser window\n\
\x20   --private-tab             Open URLs (or a blank tab) as private tabs in an existing regular window\n\
\x20   -p, --private-window      Open a Private Window (no local session, history, or media saved)\n\
\x20   --background, --bg        Open tabs in the background without stealing window focus\n\
\x20   --start-minimized         Start hidden in the system tray (opens normally if no tray is available)\n\
\x20   --profile-dir <DIR>       Use <DIR> for config, data, cache, and single-instance IPC socket\n\
\x20   -V, --version             Print version information\n\
\x20   -h, --help                Print this help message\n",
    );

    if !formatted_subs.is_empty() {
        let heading = if is_standalone {
            "\nSUBCOMMANDS:\n"
        } else {
            "\nPLUGIN SUBCOMMANDS:\n"
        };
        out.push_str(heading);
        let col_width = formatted_subs
            .iter()
            .map(|(cmd, _)| cmd.len())
            .max()
            .unwrap_or(24)
            .max(24);
        for (cmd, summary) in formatted_subs {
            out.push_str(&format!("    {cmd:<col_width$}  {summary}\n"));
        }
    }

    out
}

/// Returns `true` if the current executable is running inside `cargo test` (unit or integration tests).
pub fn is_test_env() -> bool {
    if cfg!(test) {
        return true;
    }
    if let Ok(exe) = std::env::current_exe() {
        let path_str = exe.to_string_lossy();
        if path_str.contains("/deps/")
            || path_str.contains("\\deps\\")
            || (path_str.contains("/build/") && path_str.contains("/out/"))
            || (path_str.contains("\\build\\") && path_str.contains("\\out\\"))
        {
            return true;
        }
    }
    false
}

/// Returns the unified root directory under `std::env::temp_dir()` for test artifacts (`/tmp/scry-tests`).
pub fn test_temp_root() -> PathBuf {
    // On macOS, `std::env::temp_dir()` is `/var/folders/.../T/` (~50 chars), which can push
    // sandboxed Unix domain socket paths past macOS's 104-byte `SUN_LEN` limit. Use `/tmp` so
    // every test sandbox stays well under `SUN_LEN`.
    #[cfg(target_os = "macos")]
    let base = PathBuf::from("/tmp");
    #[cfg(not(target_os = "macos"))]
    let base = std::env::temp_dir();
    let root = base.join("scry-tests");
    let _ = std::fs::create_dir_all(&root);
    root
}

/// Process-scoped default fallback directory under [`test_temp_root()`] for unconfigured test runs.
pub fn test_process_temp_dir() -> PathBuf {
    test_temp_root()
        .join(format!("pid_{}", std::process::id()))
        .join("scry")
}

/// Removes the current test process's fallback directory under [`test_temp_root()`].
pub fn cleanup_test_temp_root() {
    let pid_root = test_temp_root().join(format!("pid_{}", std::process::id()));
    if pid_root.exists() {
        let _ = std::fs::remove_dir_all(&pid_root);
    }
}

/// RAII temporary directory guard under [`test_temp_root()`] (`/tmp/scry-tests/<prefix>_<pid>_<nanos>_<seq>`)
/// that automatically removes its directory and prunes empty parent test folders on `Drop`.
#[derive(Debug, Clone)]
pub struct TestSandbox {
    path: PathBuf,
}

impl TestSandbox {
    /// Allocates a unique sandbox path under [`test_temp_root()`] without eagerly creating it on disk.
    /// Keeps path length compact so nested Unix domain socket paths stay well below `SUN_LEN` (`108` bytes).
    pub fn lazy(prefix: &str) -> Self {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let max_prefix = prefix
            .char_indices()
            .take_while(|&(i, _)| i < 16)
            .last()
            .map(|(i, c)| i + c.len_utf8())
            .unwrap_or(0);
        let short_prefix = prefix.get(..max_prefix).unwrap_or(prefix);
        let path = test_temp_root().join(format!(
            "{}_{:x}_{:x}_{:x}",
            short_prefix,
            std::process::id(),
            nanos & 0xffff_ffff_ffff,
            seq
        ));
        Self { path }
    }

    /// Allocates and creates a unique sandbox directory under [`test_temp_root()`].
    pub fn new(prefix: &str) -> Self {
        let s = Self::lazy(prefix);
        let _ = std::fs::create_dir_all(&s.path);
        s
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn root(&self) -> &Path {
        &self.path
    }

    /// Creates isolated `home`, `xdg-config`, `xdg-data`, `xdg-cache`, `xdg-runtime`, `appdata`,
    /// and `localappdata` directories inside `self.root()` and binds `HOME`, `XDG_CONFIG_HOME`,
    /// `XDG_DATA_HOME`, `XDG_CACHE_HOME`, `XDG_RUNTIME_DIR`, `APPDATA`, and `LOCALAPPDATA` on
    /// `cmd` so child CLI processes remain hermetically isolated from live user directories.
    pub fn isolate_command<'a>(
        &self,
        cmd: &'a mut std::process::Command,
    ) -> &'a mut std::process::Command {
        let root = self.root();
        for (subdir, env_key) in [
            ("home", "HOME"),
            ("xdg-config", "XDG_CONFIG_HOME"),
            ("xdg-data", "XDG_DATA_HOME"),
            ("xdg-cache", "XDG_CACHE_HOME"),
            ("xdg-runtime", "XDG_RUNTIME_DIR"),
            ("appdata", "APPDATA"),
            ("localappdata", "LOCALAPPDATA"),
        ] {
            let dir = root.join(subdir);
            let _ = std::fs::create_dir_all(&dir);
            cmd.env(env_key, dir);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(
                root.join("xdg-runtime"),
                std::fs::Permissions::from_mode(0o700),
            );
        }
        cmd
    }
}

impl std::ops::Deref for TestSandbox {
    type Target = Path;
    fn deref(&self) -> &Self::Target {
        &self.path
    }
}

impl AsRef<Path> for TestSandbox {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<std::ffi::OsStr> for TestSandbox {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.path.as_os_str()
    }
}

impl Drop for TestSandbox {
    fn drop(&mut self) {
        if self.path.exists() {
            let _ = std::fs::remove_dir_all(&self.path);
        }
        cleanup_test_temp_root();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::ThemePreset;

    #[test]
    fn test_dockable_panel_prefs_defaults_and_portable_export() {
        let prefs = DockablePanelPrefs::default();
        assert_eq!(prefs.width, 420.0);
        assert_eq!(prefs.height, 380.0);
        assert!(!prefs.detached);
        assert!(!prefs.always_on_top);

        let mut settings = ShellSettings {
            custom_config_dir: Some(PathBuf::from("/tmp/local-only")),
            ..ShellSettings::default()
        };
        settings.dockable_panels.insert(
            "chan:quick_reply".to_string(),
            DockablePanelPrefs {
                width: 520.0,
                height: 440.0,
                detached: true,
                always_on_top: true,
                x: Some(120.0),
                y: Some(80.0),
                detached_x: Some(300.0),
                detached_y: Some(200.0),
            },
        );

        let exported = settings.for_portable_export();
        assert!(exported.custom_config_dir.is_none());
        assert_eq!(
            exported.dockable_panels.get("chan:quick_reply"),
            Some(&DockablePanelPrefs {
                width: 520.0,
                height: 440.0,
                detached: true,
                always_on_top: true,
                x: Some(120.0),
                y: Some(80.0),
                detached_x: Some(300.0),
                detached_y: Some(200.0),
            })
        );
    }

    #[test]
    fn test_resolve_plugin_theme_uses_override_or_global_fallback() {
        let mut settings = ShellSettings {
            theme: "tomorrow".to_string(),
            ..ShellSettings::default()
        };
        settings.plugin_themes.insert(
            "chan".to_string(),
            PluginThemeOverride::preset(ThemePreset::YotsubaB),
        );

        assert_eq!(
            settings.resolve_plugin_theme("chan"),
            ThemePreset::YotsubaB.colors()
        );
        assert_eq!(
            settings.resolve_plugin_theme("notes"),
            ThemePreset::Tomorrow.colors()
        );
    }

    #[test]
    fn test_format_shell_help_standalone_and_multi_plugin() {
        const CHAN_SUBS: &[PluginCliSubcommand] = &[
            PluginCliSubcommand {
                name: "download",
                args_synopsis: "<TARGET> [-d <DIR>]",
                summary: "Download a thread and all media into the local archive",
            },
            PluginCliSubcommand {
                name: "rescan",
                args_synopsis: "",
                summary: "Scan the local archive directory into archive.db",
            },
        ];

        let standalone_help =
            format_shell_help("scry-chan", "scry-chan - Imageboard Browser", true, &[("chan", CHAN_SUBS)]);
        assert!(standalone_help.contains("USAGE:"));
        assert!(standalone_help.contains("scry-chan [OPTIONS] [URL...]"));
        assert!(standalone_help.contains("scry-chan <SUBCOMMAND> [ARGS...]"));
        assert!(standalone_help.contains("-n, --new-window"));
        assert!(standalone_help.contains("--private-tab"));
        assert!(standalone_help.contains("-p, --private-window"));
        assert!(standalone_help.contains("--background, --bg"));
        assert!(standalone_help.contains("--profile-dir <DIR>"));
        assert!(standalone_help.contains("-h, --help"));
        assert!(standalone_help.contains("\nSUBCOMMANDS:\n"));
        assert!(!standalone_help.contains("PLUGIN SUBCOMMANDS:"));
        assert!(standalone_help.contains("scry-chan download <TARGET> [-d <DIR>]"));
        assert!(standalone_help.contains("scry-chan rescan"));

        let multi_help = format_shell_help(
            "scry",
            "scry - Tree Style Tab Desktop Browser Shell",
            false,
            &[("chan", CHAN_SUBS), ("notes", &[])],
        );
        assert!(multi_help.contains("scry <PLUGIN_ID> <SUBCOMMAND> [ARGS...]"));
        assert!(multi_help.contains("\nPLUGIN SUBCOMMANDS:\n"));
        assert!(multi_help.contains("scry chan download <TARGET> [-d <DIR>]"));
        assert!(multi_help.contains("scry chan rescan"));

        let no_sub_help = format_shell_help("notes-app", "Notes App", true, &[("notes", &[])]);
        assert!(!no_sub_help.contains("SUBCOMMANDS:"));
    }

    #[test]
    fn test_image_scaling_mode_defaults_backwards_compat_and_bundle_roundtrip() {
        let def = ShellSettings::default();
        assert_eq!(def.image_scaling_mode, ImageScalingMode::TiledCpu);

        // Legacy shell.json without `image_scaling_mode` deserializes cleanly to TiledCpu
        let legacy: ShellSettings = serde_json::from_str(r#"{"theme":"tomorrow"}"#)
            .expect("deserialize legacy shell settings");
        assert_eq!(legacy.theme, "tomorrow");
        assert_eq!(legacy.image_scaling_mode, ImageScalingMode::TiledCpu);

        // Save/load to sandboxed disk and portable SettingsBundle export/import preserve DirectGpu
        let sandbox = TestSandbox::new("image_scaling_mode_prefs");
        let shell_path = sandbox.join("shell.json");
        let settings = ShellSettings {
            image_scaling_mode: ImageScalingMode::DirectGpu,
            custom_config_dir: Some(PathBuf::from("/tmp/local-machine-only")),
            ..ShellSettings::default()
        };
        settings.save_to(&shell_path).expect("save shell.json");
        let loaded = ShellSettings::load_from(&shell_path).expect("load shell.json");
        assert_eq!(loaded.image_scaling_mode, ImageScalingMode::DirectGpu);

        let portable = settings.for_portable_export();
        assert_eq!(portable.image_scaling_mode, ImageScalingMode::DirectGpu);
        assert!(portable.custom_config_dir.is_none());

        let bundle = SettingsBundle::new(portable, HashMap::new());
        let bundle_json = bundle.to_json_pretty().expect("serialize bundle");
        assert!(bundle_json.contains("\"direct_gpu\""));
        let imported = SettingsBundle::from_json_str(&bundle_json).expect("import bundle");
        assert_eq!(imported.shell.image_scaling_mode, ImageScalingMode::DirectGpu);
    }

    #[test]
    fn test_smooth_scrolling_defaults_disabled_backwards_compat_and_bundle_roundtrip() {
        let def = ShellSettings::default();
        assert!(!def.smooth_wheel_scrolling);
        assert!(!def.smooth_keyboard_scrolling);

        // Legacy shell.json without smooth scrolling fields deserializes safely as false
        let legacy: ShellSettings = serde_json::from_str(r#"{"theme":"dark"}"#)
            .expect("deserialize legacy shell settings");
        assert!(!legacy.smooth_wheel_scrolling);
        assert!(!legacy.smooth_keyboard_scrolling);

        // Save/load and portable SettingsBundle export/import preserve both flags
        let sandbox = TestSandbox::new("smooth_scrolling_prefs");
        let shell_path = sandbox.join("shell.json");
        let settings = ShellSettings {
            smooth_wheel_scrolling: true,
            smooth_keyboard_scrolling: true,
            ..ShellSettings::default()
        };
        settings.save_to(&shell_path).expect("save shell.json");
        let loaded = ShellSettings::load_from(&shell_path).expect("load shell.json");
        assert!(loaded.smooth_wheel_scrolling);
        assert!(loaded.smooth_keyboard_scrolling);

        let portable = settings.for_portable_export();
        assert!(portable.smooth_wheel_scrolling);
        assert!(portable.smooth_keyboard_scrolling);

        let bundle = SettingsBundle::new(portable, HashMap::new());
        let bundle_json = bundle.to_json_pretty().expect("serialize bundle");
        let imported = SettingsBundle::from_json_str(&bundle_json).expect("import bundle");
        assert!(imported.shell.smooth_wheel_scrolling);
        assert!(imported.shell.smooth_keyboard_scrolling);
    }

    #[test]
    fn test_post_font_size_normalization_and_stepping() {
        assert_eq!(DEFAULT_POST_FONT_SIZE_PT, 13);
        assert_eq!(MIN_POST_FONT_SIZE_PT, 9);
        assert_eq!(MAX_POST_FONT_SIZE_PT, 28);
        assert_eq!(normalize_post_font_size(0), 13);
        assert_eq!(normalize_post_font_size(5), 9);
        assert_eq!(normalize_post_font_size(16), 16);
        assert_eq!(normalize_post_font_size(40), 28);
        assert!((post_font_scale(13) - 1.0).abs() < 1e-6);
        assert!((post_font_scale(26) - 2.0).abs() < 1e-6);
        assert_eq!(scaled_font_pt(13.0, 1.0), 13.0);
        assert_eq!(scaled_font_pt(20.0, 0.1), 10.0);
        assert_eq!(scaled_font_pt(12.0, 0.1), 8.0);
        assert_eq!(scaled_font_pt(12.0, 5.0), 36.0);
        assert_eq!(scaled_font_pt(12.0, f32::NAN), 12.0);
        assert_eq!(scaled_font_pt(12.0, f32::INFINITY), 12.0);
        assert_eq!(scaled_font_pt(12.0, f32::NEG_INFINITY), 12.0);

        let mut settings = ShellSettings::default();
        assert_eq!(settings.effective_post_font_size(), 13);
        assert!((settings.effective_post_font_scale() - 1.0).abs() < 1e-6);

        assert_eq!(settings.step_post_font_size(3), 16);
        assert_eq!(settings.step_post_font_size(100), 28);
        assert_eq!(settings.step_post_font_size(-100), 9);
        settings.reset_post_font_size();
        assert_eq!(settings.effective_post_font_size(), 13);

        settings.step_post_font_size(5);
        assert_eq!(settings.post_font_size, 18);
        settings.reset_display_and_typography();
        assert_eq!(settings.post_font_size, 13);

        // Explicit `shell.post_font_size` in SettingsBundle round-trips cleanly
        let explicit_bundle_json = r#"{
            "version": 1,
            "shell": { "theme": "dark", "post_font_size": 14 },
            "plugins": { "chan": { "post_font_size": 22 } }
        }"#;
        let imported_explicit =
            SettingsBundle::from_json_str(explicit_bundle_json).expect("import explicit bundle");
        assert_eq!(imported_explicit.shell.post_font_size, 14);
    }

    #[test]
    fn test_short_protocols_defaults_expansion_and_text_roundtrip() {
        let s = ShellSettings::default();
        assert_eq!(
            s.expand_short_protocol("4:/g/").as_deref(),
            Some("https://boards.4chan.org/g/")
        );
        assert_eq!(
            s.expand_short_protocol("4:g/catalog").as_deref(),
            Some("https://boards.4chan.org/g/catalog")
        );
        assert_eq!(
            s.expand_short_protocol("8:/v/").as_deref(),
            Some("https://8chan.moe/v/")
        );
        assert_eq!(
            s.expand_short_protocol("x:rustlang").as_deref(),
            Some("https://x.com/rustlang")
        );
        assert_eq!(
            s.expand_short_protocol("r:/r/rust").as_deref(),
            Some("https://www.reddit.com/r/rust")
        );
        assert_eq!(
            s.expand_short_protocol("R:r/rust/comments/abc123/test").as_deref(),
            Some("https://www.reddit.com/r/rust/comments/abc123/test")
        );

        // Reserved schemes are never shadowed
        assert_eq!(s.expand_short_protocol("https://boards.4chan.org/g/"), None);
        assert_eq!(s.expand_short_protocol("scry://settings"), None);
        assert_eq!(s.expand_short_protocol("x://trends"), None);
        assert_eq!(s.expand_short_protocol("x://home"), None);
        assert_eq!(s.expand_short_protocol("note:welcome"), None);

        // Round-trip formatting + custom protocols + `{}` template
        let formatted = format_short_protocols_text(&s.short_protocols);
        let with_custom = format!(
            "{formatted}\n# custom\ngh: = https://github.com/\nddg = https://duckduckgo.com/?q={{}}\n"
        );
        let parsed = parse_short_protocols_text(&with_custom).expect("parse custom protocols");
        assert_eq!(
            expand_short_protocol("gh:rust-lang/rust", &parsed).as_deref(),
            Some("https://github.com/rust-lang/rust")
        );
        assert_eq!(
            expand_short_protocol("ddg:rust", &parsed).as_deref(),
            Some("https://duckduckgo.com/?q=rust")
        );

        // Reserved scheme rejected in parser
        assert!(parse_short_protocols_text("https: = https://evil.example/").is_err());
        assert!(parse_short_protocols_text("broken line without equals").is_err());
    }

    #[test]
    fn test_focus_scroll_alignment_defaults_serde_and_bundle_roundtrip() {
        let def = ShellSettings::default();
        assert_eq!(def.focus_scroll_alignment, FocusScrollAlignment::NearestEdge);
        assert_eq!(
            def.scroll_prefs().focus_alignment,
            FocusScrollAlignment::NearestEdge
        );

        // Legacy shell.json without focus_scroll_alignment defaults to NearestEdge
        let legacy: ShellSettings = serde_json::from_str("{}").expect("legacy shell.json");
        assert_eq!(
            legacy.focus_scroll_alignment,
            FocusScrollAlignment::NearestEdge
        );

        for mode in FocusScrollAlignment::ALL {
            let s = ShellSettings {
                focus_scroll_alignment: mode,
                ..ShellSettings::default()
            };
            let json = serde_json::to_string(&s).expect("serialize");
            assert!(
                json.contains(&format!("\"{}\"", mode.id())),
                "expected snake_case id {} in {json}",
                mode.id()
            );
            let loaded: ShellSettings = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(loaded.focus_scroll_alignment, mode);
            assert_eq!(loaded.scroll_prefs().focus_alignment, mode);

            let bundle = SettingsBundle::new(s.for_portable_export(), HashMap::new());
            let b_json = serde_json::to_string(&bundle).expect("bundle json");
            let imported: SettingsBundle = serde_json::from_str(&b_json).expect("bundle import");
            assert_eq!(imported.shell.focus_scroll_alignment, mode);
        }
    }

    #[test]
    fn test_shell_settings_network_proxy_serde_roundtrip_and_permissions() {
        // Legacy shell.json without `network_proxy` defaults to System with no overrides.
        let legacy: ShellSettings = serde_json::from_str("{}").expect("legacy shell.json");
        assert_eq!(legacy.network_proxy.global.mode, crate::ProxyMode::System);
        assert!(legacy.network_proxy.plugin_overrides.is_empty());

        let mut s = ShellSettings::default();
        s.network_proxy.global =
            crate::ProxyPolicy::manual("socks5h://127.0.0.1:9050", "localhost,127.0.0.1");
        s.network_proxy
            .set_plugin_override("rss", Some(crate::ProxyPolicy::direct()));

        let sandbox = TestSandbox::new("shell_settings_network_proxy");
        let shell_path = sandbox.join("shell.json");
        s.save_to(&shell_path).expect("save shell.json");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&shell_path)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "shell.json must be persisted with 0600 permissions");
        }

        let loaded = ShellSettings::load_from(&shell_path).expect("load shell.json");
        assert_eq!(loaded.network_proxy, s.network_proxy);

        s.reset_network_proxy();
        assert_eq!(s.network_proxy, crate::NetworkProxySettings::default());
    }

    #[test]
    fn test_portable_export_strips_proxy_credentials() {
        let mut s = ShellSettings::default();
        s.network_proxy.global = crate::ProxyPolicy::manual(
            "http://alice:s3cr3tGlobalPass@proxy.internal:8080",
            "localhost",
        );
        s.network_proxy.set_plugin_override(
            "chan",
            Some(crate::ProxyPolicy::manual(
                "socks5h://bob:s3cr3tChanPass@127.0.0.1:9050",
                "",
            )),
        );

        let exported = s.for_portable_export();
        assert_eq!(exported.network_proxy.global.url, "http://proxy.internal:8080");
        assert_eq!(exported.network_proxy.global.no_proxy, "localhost");
        assert_eq!(
            exported
                .network_proxy
                .plugin_overrides
                .get("chan")
                .map(|p| p.url.as_str()),
            Some("socks5h://127.0.0.1:9050")
        );

        let bundle = SettingsBundle::new(exported, HashMap::new());
        let json = bundle.to_json_pretty().expect("serialize bundle");
        assert!(!json.contains("s3cr3tGlobalPass"));
        assert!(!json.contains("s3cr3tChanPass"));
        assert!(!json.contains("alice:"));
        assert!(!json.contains("bob:"));
    }

    #[test]
    fn test_tray_behavior_settings_defaults_invariants_and_persistence() {
        let def = ShellSettings::default();
        assert!(!def.tray_icon_enabled);
        assert!(!def.close_to_tray);
        assert!(!def.minimize_to_tray);

        // Legacy shell.json without tray fields deserializes to all false.
        let legacy: ShellSettings = serde_json::from_str(r#"{"theme":"dark"}"#).expect("legacy");
        assert!(!legacy.tray_icon_enabled);
        assert!(!legacy.close_to_tray);
        assert!(!legacy.minimize_to_tray);

        // Normalization invariant: close_to_tray or minimize_to_tray forces tray_icon_enabled = true.
        let bad_close = serde_json::from_str::<ShellSettings>(r#"{"close_to_tray":true}"#)
            .expect("parse")
            .normalized();
        assert!(bad_close.tray_icon_enabled);
        assert!(bad_close.close_to_tray);
        assert!(!bad_close.minimize_to_tray);

        let bad_min = serde_json::from_str::<ShellSettings>(r#"{"minimize_to_tray":true}"#)
            .expect("parse")
            .normalized();
        assert!(bad_min.tray_icon_enabled);
        assert!(bad_min.minimize_to_tray);
        assert!(!bad_min.close_to_tray);

        // Setter invariants: enabling close/minimize enables icon; disabling icon disables both.
        let mut s = ShellSettings::default();
        s.set_close_to_tray(true);
        assert!(s.tray_icon_enabled);
        assert!(s.close_to_tray);
        s.set_minimize_to_tray(true);
        assert!(s.tray_icon_enabled);
        assert!(s.minimize_to_tray);
        s.set_tray_icon_enabled(false);
        assert!(!s.tray_icon_enabled);
        assert!(!s.close_to_tray);
        assert!(!s.minimize_to_tray);

        // Save/load & SettingsBundle roundtrip.
        s.set_close_to_tray(true);
        let sandbox = TestSandbox::new("tray_behavior_prefs");
        let shell_path = sandbox.join("shell.json");
        s.save_to(&shell_path).expect("save shell.json");
        let loaded = ShellSettings::load_from(&shell_path).expect("load shell.json");
        assert!(loaded.tray_icon_enabled);
        assert!(loaded.close_to_tray);
        assert!(!loaded.minimize_to_tray);

        let bundle = SettingsBundle::new(s.for_portable_export(), HashMap::new());
        let json = bundle.to_json_pretty().expect("serialize bundle");
        let imported = SettingsBundle::from_json_str(&json).expect("import bundle");
        assert!(imported.shell.tray_icon_enabled);
        assert!(imported.shell.close_to_tray);
        assert!(!imported.shell.minimize_to_tray);
    }

    #[test]
    fn test_start_minimized_cli_parsing_and_help_text() {
        let multi = parse_shell_cli_args(["--start-minimized"], None, &[]).expect("parse scry");
        match multi {
            ParsedShellCli::GuiLaunch(req) => {
                assert!(req.start_minimized);
                assert!(!req.is_empty_default());
                assert!(req.urls.is_empty());
            }
            other => panic!("expected GuiLaunch, got {other:?}"),
        }

        let standalone = parse_shell_cli_args(
            ["--start-minimized", "https://boards.4chan.org/g/"],
            Some(("chan", &["download"])),
            &[],
        )
        .expect("parse scry-chan");
        match standalone {
            ParsedShellCli::GuiLaunch(req) => {
                assert!(req.start_minimized);
                assert_eq!(req.urls, vec!["https://boards.4chan.org/g/".to_string()]);
            }
            other => panic!("expected GuiLaunch, got {other:?}"),
        }

        let multi_help = format_shell_help("scry", "scry", false, &[]);
        assert!(multi_help.contains("--start-minimized"));
        let chan_help = format_shell_help("scry-chan", "scry-chan", true, &[]);
        assert!(chan_help.contains("--start-minimized"));
        let x_help = format_shell_help("scry-x", "scry-x", true, &[]);
        assert!(x_help.contains("--start-minimized"));
    }

    #[test]
    fn test_link_embed_mode_defaults_privacy_and_serde() {
        assert_eq!(LinkEmbedMode::default(), LinkEmbedMode::ClickToLoad);
        assert_eq!(
            LinkEmbedMode::Off.effective_for_privacy(false),
            LinkEmbedMode::Off
        );
        assert_eq!(
            LinkEmbedMode::Off.effective_for_privacy(true),
            LinkEmbedMode::Off
        );
        assert_eq!(
            LinkEmbedMode::ClickToLoad.effective_for_privacy(false),
            LinkEmbedMode::ClickToLoad
        );
        assert_eq!(
            LinkEmbedMode::ClickToLoad.effective_for_privacy(true),
            LinkEmbedMode::ClickToLoad
        );
        assert_eq!(
            LinkEmbedMode::AutoLoad.effective_for_privacy(false),
            LinkEmbedMode::AutoLoad
        );
        // PrivateTab must always downgrade AutoLoad -> ClickToLoad.
        assert_eq!(
            LinkEmbedMode::AutoLoad.effective_for_privacy(true),
            LinkEmbedMode::ClickToLoad
        );

        // Existing shell.json without link_embed_mode deserializes cleanly to ClickToLoad.
        let legacy: ShellSettings =
            serde_json::from_str(r#"{"theme":"dark"}"#).expect("legacy shell.json");
        assert_eq!(legacy.link_embed_mode, LinkEmbedMode::ClickToLoad);

        // Snake-case serde roundtrip across all variants + ShellSettings persistence.
        for (mode, expected_json) in [
            (LinkEmbedMode::Off, "\"off\""),
            (LinkEmbedMode::ClickToLoad, "\"click_to_load\""),
            (LinkEmbedMode::AutoLoad, "\"auto_load\""),
        ] {
            let encoded = serde_json::to_string(&mode).expect("serialize mode");
            assert_eq!(encoded, expected_json);
            let decoded: LinkEmbedMode = serde_json::from_str(&encoded).expect("deserialize mode");
            assert_eq!(decoded, mode);
        }

        let mut settings = ShellSettings::default();
        assert_eq!(settings.link_embed_mode, LinkEmbedMode::ClickToLoad);
        settings.link_embed_mode = LinkEmbedMode::AutoLoad;
        let sandbox = TestSandbox::new("link_embed_mode_settings");
        let path = sandbox.join("shell.json");
        settings.save_to(&path).expect("save shell.json");
        let reloaded = ShellSettings::load_from(&path).expect("reload shell.json");
        assert_eq!(reloaded.link_embed_mode, LinkEmbedMode::AutoLoad);
    }

    #[test]
    fn settings_bundle_save_to_writes_atomically_with_0600() {
        let sandbox = TestSandbox::new("settings_bundle_atomic_0600");
        let path = sandbox.join("bundle.json");
        let bundle = SettingsBundle::new(ShellSettings::default(), HashMap::new());
        bundle.save_to(&path).expect("save bundle");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path)
                .expect("stat bundle")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "SettingsBundle::save_to must set 0600 permissions");
        }
        let reloaded = SettingsBundle::load_from(&path).expect("reload bundle");
        assert_eq!(reloaded.version, bundle.version);
    }
}
