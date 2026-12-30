use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::keybind::{
    STREAM_ACTION_ALIGN_BOTTOM, STREAM_ACTION_ALIGN_TOP, STREAM_ACTION_BOTTOM,
    STREAM_ACTION_CLEAR_SELECTION, STREAM_ACTION_JUMP_BACK, STREAM_ACTION_JUMP_FORWARD,
    STREAM_ACTION_JUMP_TO_NESTED_POST, STREAM_ACTION_NEST_CHILD, STREAM_ACTION_NEST_EXPAND_SUBTREE,
    STREAM_ACTION_NEST_PARENT, STREAM_ACTION_NEST_ROOT,
    STREAM_ACTION_NEXT, STREAM_ACTION_NEXT_NESTED, STREAM_ACTION_PAGE_DOWN, STREAM_ACTION_PAGE_UP,
    STREAM_ACTION_PREV, STREAM_ACTION_PREV_NESTED, STREAM_ACTION_SCROLL_DOWN,
    STREAM_ACTION_SCROLL_UP, STREAM_ACTION_TOGGLE_SELECTED_ONLY, STREAM_ACTION_TOGGLE_SELECTION,
    STREAM_ACTION_TOP,
};

/// Default pixel width cap (`760`px) when using [`CardWidthMode::Tight`] or [`CardWidthMode::Fixed`].
pub const DEFAULT_CARD_MAX_WIDTH: u32 = 760;

/// Maximum visible item count rendered unvirtualized (`0..n` with zero spacers).
pub const VIRTUAL_STREAM_THRESHOLD: usize = 80;

/// Quantization chunk size (`4` items) for virtualized stream window slices.
pub const VIRTUAL_STREAM_CHUNK_SIZE: usize = 4;

/// Default vertical spacing (`12.0`px) between cards in a [`VirtualStreamPlan`].
pub const VIRTUAL_STREAM_CARD_SPACING: f32 = 12.0;

/// First reserved `u64` key (`u64::MAX - 16`) for spacer and placeholder widgets inside a keyed
/// virtual column; all stream item keys must be strictly `< VIRTUAL_STREAM_SENTINEL_START`.
pub const VIRTUAL_STREAM_SENTINEL_START: u64 = u64::MAX - 16;

/// Maximum number of intra-stream focus positions retained in a [`StreamJumpList`].
pub const MAX_STREAM_JUMP_ENTRIES: usize = 100;

/// Clamps any raw `u64` item key below [`VIRTUAL_STREAM_SENTINEL_START`] so it never collides with
/// virtualization spacer or placeholder sentinels.
pub fn clamp_stream_item_key(raw: u64) -> u64 {
    raw.min(VIRTUAL_STREAM_SENTINEL_START - 1)
}

/// Computes the vertical pixel distance (`80%` of `viewport_height`, floored at `240.0`px viewport
/// / `80.0`px step) for a single `stream_page_up` or `stream_page_down` scroll action.
pub fn stream_page_scroll_delta(viewport_height: f32) -> f32 {
    let vh = if viewport_height.is_finite() {
        viewport_height.max(240.0)
    } else {
        240.0
    };
    (vh * 0.8).max(80.0)
}

fn sanitize_jump_scroll_y(scroll_y: f32) -> f32 {
    if scroll_y.is_finite() {
        scroll_y.max(0.0)
    } else {
        0.0
    }
}

/// Snapshot of an intra-stream focus target (`item_key`, optional `sub_key`) and viewport
/// `scroll_y` offset stored inside a [`StreamJumpList`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamJumpEntry<SubKey = ()> {
    pub item_key: u64,
    pub sub_key: Option<SubKey>,
    pub scroll_y: f32,
}

impl<SubKey> StreamJumpEntry<SubKey> {
    pub fn new(item_key: u64, sub_key: Option<SubKey>, scroll_y: f32) -> Self {
        Self {
            item_key: clamp_stream_item_key(item_key),
            sub_key,
            scroll_y: sanitize_jump_scroll_y(scroll_y),
        }
    }

    pub fn root(item_key: u64, scroll_y: f32) -> Self {
        Self::new(item_key, None, scroll_y)
    }

    pub fn sub(item_key: u64, sub_key: SubKey, scroll_y: f32) -> Self {
        Self::new(item_key, Some(sub_key), scroll_y)
    }

    pub fn same_target(&self, other: &Self) -> bool
    where
        SubKey: PartialEq,
    {
        self.item_key == other.item_key && self.sub_key == other.sub_key
    }
}

/// Per-tab bounded (`100`-entry) back and forward stack of intra-stream focus positions and scroll
/// offsets recorded before quote, ancestor, or cross-reference jumps inside a [`VirtualStream`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamJumpList<SubKey = ()> {
    entries: Vec<StreamJumpEntry<SubKey>>,
    cursor: usize,
}

impl<SubKey> Default for StreamJumpList<SubKey> {
    fn default() -> Self {
        Self::new()
    }
}

impl<SubKey> StreamJumpList<SubKey> {
    pub const MAX_ENTRIES: usize = MAX_STREAM_JUMP_ENTRIES;

    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            cursor: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn entries(&self) -> &[StreamJumpEntry<SubKey>] {
        &self.entries
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.cursor = 0;
    }

    pub fn can_jump_forward(&self) -> bool {
        self.cursor.saturating_add(1) < self.entries.len()
    }
}

impl<SubKey: Clone + PartialEq> StreamJumpList<SubKey> {
    pub fn can_jump_backward(&self, current: &StreamJumpEntry<SubKey>) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        if self.cursor >= self.entries.len() {
            self.entries.len() > 1
                || self
                    .entries
                    .last()
                    .is_some_and(|last| !last.same_target(current))
        } else if self.cursor.saturating_add(1) == self.entries.len()
            && self
                .entries
                .get(self.cursor)
                .is_some_and(|cur| !cur.same_target(current))
        {
            true
        } else {
            self.cursor > 0
        }
    }

    /// Records `origin` before jumping to a new intra-stream target, truncating any forward branch
    /// ahead of `cursor`, deduplicating consecutive identical focus keys, and enforcing the
    /// [`MAX_STREAM_JUMP_ENTRIES`] (`100`) ring bound.
    pub fn record_jump(&mut self, origin: StreamJumpEntry<SubKey>) {
        let normalized = StreamJumpEntry::new(origin.item_key, origin.sub_key, origin.scroll_y);
        if self.cursor < self.entries.len() {
            self.entries.truncate(self.cursor);
        }
        if let Some(last) = self.entries.last_mut()
            && last.same_target(&normalized)
        {
            last.scroll_y = normalized.scroll_y;
            self.cursor = self.entries.len();
            return;
        }
        self.entries.push(normalized);
        if self.entries.len() > Self::MAX_ENTRIES {
            let overflow = self.entries.len() - Self::MAX_ENTRIES;
            self.entries.drain(0..overflow);
        }
        self.cursor = self.entries.len();
    }

    /// Steps backward (`Ctrl+o`) from `current`, saving the live tip when stepping back from the
    /// head of history so a subsequent [`Self::jump_forward`] (`Ctrl+i`) restores `current`.
    pub fn jump_backward(
        &mut self,
        current: StreamJumpEntry<SubKey>,
    ) -> Option<StreamJumpEntry<SubKey>> {
        if self.entries.is_empty() {
            return None;
        }
        let normalized = StreamJumpEntry::new(current.item_key, current.sub_key, current.scroll_y);

        if self.cursor >= self.entries.len() {
            if let Some(last) = self.entries.last_mut()
                && last.same_target(&normalized)
            {
                last.scroll_y = normalized.scroll_y;
                self.cursor = self.entries.len().saturating_sub(1);
            } else {
                self.entries.push(normalized);
                if self.entries.len() > Self::MAX_ENTRIES {
                    let overflow = self.entries.len() - Self::MAX_ENTRIES;
                    self.entries.drain(0..overflow);
                }
                self.cursor = self.entries.len().saturating_sub(1);
            }
        } else if self.cursor.saturating_add(1) == self.entries.len()
            && self
                .entries
                .get(self.cursor)
                .is_some_and(|cur| !cur.same_target(&normalized))
        {
            self.entries.push(normalized);
            if self.entries.len() > Self::MAX_ENTRIES {
                let overflow = self.entries.len() - Self::MAX_ENTRIES;
                self.entries.drain(0..overflow);
            }
            self.cursor = self.entries.len().saturating_sub(1);
        } else if let Some(slot) = self.entries.get_mut(self.cursor)
            && slot.same_target(&normalized)
        {
            slot.scroll_y = normalized.scroll_y;
        }

        if self.cursor > 0 {
            self.cursor -= 1;
            self.entries.get(self.cursor).cloned()
        } else {
            None
        }
    }

    /// Steps backward one entry directly from the current `cursor` without pushing a new live tip
    /// snapshot, used when skipping unresolvable intermediate history entries.
    pub fn step_backward_from_cursor(&mut self) -> Option<StreamJumpEntry<SubKey>> {
        if self.cursor > 0 && !self.entries.is_empty() {
            self.cursor = self.cursor.min(self.entries.len()).saturating_sub(1);
            self.entries.get(self.cursor).cloned()
        } else {
            None
        }
    }

    /// Steps forward (`Ctrl+i`) in intra-stream jump history when available.
    pub fn jump_forward(&mut self) -> Option<StreamJumpEntry<SubKey>> {
        if self.cursor.saturating_add(1) < self.entries.len() {
            self.cursor += 1;
            self.entries.get(self.cursor).cloned()
        } else {
            None
        }
    }
}

/// Identifies a root stream item (`sub_key: None`) or an intra-card sub-item (`sub_key: Some(...)`)
/// together with an optional `attachment_idx` (`0` for single-media items and hydrated body pools)
/// for per-attachment inline media expansion, tall-body expansion, and window-hydrated text buffers.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StreamItemKey<SubKey = ()> {
    pub item_key: u64,
    pub sub_key: Option<SubKey>,
    #[serde(default)]
    pub attachment_idx: usize,
}

impl<SubKey> StreamItemKey<SubKey> {
    pub fn new(item_key: u64, sub_key: Option<SubKey>) -> Self {
        Self::with_attachment(item_key, sub_key, 0)
    }

    pub fn with_attachment(item_key: u64, sub_key: Option<SubKey>, attachment_idx: usize) -> Self {
        Self {
            item_key: clamp_stream_item_key(item_key),
            sub_key,
            attachment_idx,
        }
    }

    pub fn root(item_key: u64) -> Self {
        Self::with_attachment(item_key, None, 0)
    }

    pub fn root_attachment(item_key: u64, attachment_idx: usize) -> Self {
        Self::with_attachment(item_key, None, attachment_idx)
    }

    pub fn sub(item_key: u64, sub_key: SubKey) -> Self {
        Self::with_attachment(item_key, Some(sub_key), 0)
    }

    pub fn sub_attachment(item_key: u64, sub_key: SubKey, attachment_idx: usize) -> Self {
        Self::with_attachment(item_key, Some(sub_key), attachment_idx)
    }
}

/// Horizontal sizing rule for stream cards specifying shrink-to-fit width up to an optional cap
/// (`Tight`), a fixed pixel width (`Fixed`), or full stream width (`Expand`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardWidthMode {
    #[default]
    Tight,
    Fixed,
    Expand,
}

/// Inline media expansion state for an item inside a [`VirtualStream`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaExpansionMode {
    #[default]
    Thumbnail,
    Fit,
    FullResolution,
}

impl MediaExpansionMode {
    pub fn is_expanded(self) -> bool {
        !matches!(self, Self::Thumbnail)
    }

    pub fn is_full_resolution(self) -> bool {
        matches!(self, Self::FullResolution)
    }
}

/// Describes up to two contiguous non-overlapping index ranges of visible items to mount in a
/// virtualized stream, along with exact pixel heights for top, middle, and bottom spacers.
#[derive(Debug, Clone, PartialEq)]
pub struct VirtualStreamPlan {
    pub top_spacer_px: f32,
    pub first_range: Range<usize>,
    pub middle_spacer_px: f32,
    pub second_range: Option<Range<usize>>,
    pub bottom_spacer_px: f32,
}

impl VirtualStreamPlan {
    /// Returns the total number of mounted items across `first_range` and `second_range`.
    pub fn mounted_count(&self) -> usize {
        self.first_range.len()
            + self
                .second_range
                .as_ref()
                .map_or(0, std::ops::Range::len)
    }

    /// Returns `true` if `index` is mounted in either `first_range` or `second_range`.
    pub fn contains(&self, index: usize) -> bool {
        self.first_range.contains(&index)
            || self
                .second_range
                .as_ref()
                .is_some_and(|r| r.contains(&index))
    }

    /// Iterates over every mounted visible item index in ascending order.
    pub fn mounted_indices(&self) -> impl Iterator<Item = usize> + '_ {
        self.first_range
            .clone()
            .chain(self.second_range.clone().into_iter().flatten())
    }

    /// Returns the up-to-two non-empty index ranges requiring UI buffer hydration, derived
    /// directly from this plan's mounted slices so mounted cards and hydrated buffers never drift.
    pub fn hydration_ranges(&self) -> [Option<Range<usize>>; 2] {
        [
            (!self.first_range.is_empty()).then(|| self.first_range.clone()),
            self.second_range
                .as_ref()
                .filter(|r| !r.is_empty())
                .cloned(),
        ]
    }

    /// Returns `true` if `index` lies inside the active hydration window of this plan.
    pub fn is_hydrated(&self, index: usize) -> bool {
        self.contains(index)
    }

    /// Iterates over every item index in the active hydration window in ascending order.
    pub fn hydration_indices(&self) -> impl Iterator<Item = usize> + '_ {
        self.mounted_indices()
    }
}

/// Returns `true` when `index` falls inside the exact-shaping geometry lookahead window (`<= 220`
/// total items, within `±64` items of `focused_vis_idx` or current scroll-ratio center, or in the
/// trailing `48` items).
pub fn is_within_geometry_lookahead(
    index: usize,
    len: usize,
    focused_vis_idx: Option<usize>,
    scroll_y: f32,
    content_height: f32,
) -> bool {
    if len <= 220 || index + 48 >= len {
        return true;
    }
    if let Some(f) = focused_vis_idx {
        let f_chunk = (f / VIRTUAL_STREAM_CHUNK_SIZE) * VIRTUAL_STREAM_CHUNK_SIZE;
        if index.abs_diff(f_chunk) <= 64 {
            return true;
        }
    }
    let ratio = if content_height > 1.0 {
        (scroll_y / content_height).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let approx_scroll_idx = ((ratio * (len as f32)).round() as usize).min(len.saturating_sub(1));
    let s_chunk = (approx_scroll_idx / VIRTUAL_STREAM_CHUNK_SIZE) * VIRTUAL_STREAM_CHUNK_SIZE;
    index.abs_diff(s_chunk) <= 64
}

/// Computes a safe, viewport-centered index range `[start..end)` for `HintMode` target collection
/// on a [`VirtualStream`]-backed list of `item_count` items.
///
/// Uses measured `stream.content_height` (when available) instead of a fixed per-item pixel guess
/// so tall cards with thumbnails, expanded media, or nested replies never overshoot `item_count`,
/// and anchors the window around `stream.focused_idx` (which `VirtualStream` clamps into the
/// visible viewport on every scroll and updates immediately on every quote/item jump).
pub fn visible_stream_hint_range<SubKey>(
    stream: &VirtualStream<SubKey>,
    item_count: usize,
    fallback_vp_h: f32,
    fallback_est_h: f32,
) -> Range<usize> {
    if item_count == 0 {
        return 0..0;
    }
    let vp_h = if stream.viewport_height > 120.0 {
        stream.viewport_height
    } else {
        fallback_vp_h.max(240.0)
    };
    let has_measured_content =
        stream.content_height.is_finite() && stream.content_height >= (item_count as f32) * 32.0;
    let avg_h = if has_measured_content {
        (stream.content_height / (item_count as f32)).max(40.0)
    } else {
        fallback_est_h.max(40.0)
    };
    let vis_count = ((vp_h / avg_h).ceil() as usize)
        .clamp(4, 32)
        .saturating_add(4);
    let focused = stream.focused_idx.min(item_count.saturating_sub(1));
    let scroll_y = if stream.scroll_y.is_finite() {
        stream.scroll_y.max(0.0)
    } else {
        0.0
    };
    let scroll_start = if has_measured_content {
        ((scroll_y / avg_h).floor() as usize).min(item_count.saturating_sub(1))
    } else {
        focused.saturating_sub(2)
    };
    let mut start = scroll_start;
    let mut end = start.saturating_add(vis_count).min(item_count);
    if focused < start || focused >= end {
        start = focused.saturating_sub(2);
        end = start.saturating_add(vis_count).min(item_count);
    } else if focused.saturating_sub(start) < 2 {
        start = focused.saturating_sub(2);
    }
    if end == item_count && end.saturating_sub(start) < vis_count {
        start = item_count.saturating_sub(vis_count);
    }
    start..end
}

/// Canonical domain-neutral navigation, scroll, jump-list, and selection commands shared across
/// every [`VirtualStream`]-backed view (`UnifiedFeed`, `XCore`, `ChanCore`/`TabSession`, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamCommand {
    Next,
    Prev,
    Top,
    Bottom,
    AlignTop,
    AlignBottom,
    ScrollUp,
    ScrollDown,
    PageUp,
    PageDown,
    JumpBack,
    JumpForward,
    ToggleSelection,
    ClearSelection,
    ToggleSelectedOnly,
}

impl StreamCommand {
    /// All 15 canonical domain-neutral stream commands in stable order.
    pub const ALL: [Self; 15] = [
        Self::Next,
        Self::Prev,
        Self::Top,
        Self::Bottom,
        Self::AlignTop,
        Self::AlignBottom,
        Self::ScrollUp,
        Self::ScrollDown,
        Self::PageUp,
        Self::PageDown,
        Self::JumpBack,
        Self::JumpForward,
        Self::ToggleSelection,
        Self::ClearSelection,
        Self::ToggleSelectedOnly,
    ];

    /// Parses a canonical `STREAM_ACTION_*` identifier into a [`StreamCommand`].
    pub fn from_action_name(action: &str) -> Option<Self> {
        match action {
            STREAM_ACTION_NEXT => Some(Self::Next),
            STREAM_ACTION_PREV => Some(Self::Prev),
            STREAM_ACTION_TOP => Some(Self::Top),
            STREAM_ACTION_BOTTOM => Some(Self::Bottom),
            STREAM_ACTION_ALIGN_TOP => Some(Self::AlignTop),
            STREAM_ACTION_ALIGN_BOTTOM => Some(Self::AlignBottom),
            STREAM_ACTION_SCROLL_UP => Some(Self::ScrollUp),
            STREAM_ACTION_SCROLL_DOWN => Some(Self::ScrollDown),
            STREAM_ACTION_PAGE_UP => Some(Self::PageUp),
            STREAM_ACTION_PAGE_DOWN => Some(Self::PageDown),
            STREAM_ACTION_JUMP_BACK => Some(Self::JumpBack),
            STREAM_ACTION_JUMP_FORWARD => Some(Self::JumpForward),
            STREAM_ACTION_TOGGLE_SELECTION => Some(Self::ToggleSelection),
            STREAM_ACTION_CLEAR_SELECTION => Some(Self::ClearSelection),
            STREAM_ACTION_TOGGLE_SELECTED_ONLY => Some(Self::ToggleSelectedOnly),
            _ => None,
        }
    }

    /// Returns the canonical `STREAM_ACTION_*` identifier for this command.
    pub const fn action_name(&self) -> &'static str {
        match self {
            Self::Next => STREAM_ACTION_NEXT,
            Self::Prev => STREAM_ACTION_PREV,
            Self::Top => STREAM_ACTION_TOP,
            Self::Bottom => STREAM_ACTION_BOTTOM,
            Self::AlignTop => STREAM_ACTION_ALIGN_TOP,
            Self::AlignBottom => STREAM_ACTION_ALIGN_BOTTOM,
            Self::ScrollUp => STREAM_ACTION_SCROLL_UP,
            Self::ScrollDown => STREAM_ACTION_SCROLL_DOWN,
            Self::PageUp => STREAM_ACTION_PAGE_UP,
            Self::PageDown => STREAM_ACTION_PAGE_DOWN,
            Self::JumpBack => STREAM_ACTION_JUMP_BACK,
            Self::JumpForward => STREAM_ACTION_JUMP_FORWARD,
            Self::ToggleSelection => STREAM_ACTION_TOGGLE_SELECTION,
            Self::ClearSelection => STREAM_ACTION_CLEAR_SELECTION,
            Self::ToggleSelectedOnly => STREAM_ACTION_TOGGLE_SELECTED_ONLY,
        }
    }
}

/// Outcome returned by [`VirtualStream::execute_command`], describing whether the command was
/// handled, any resulting scroll target / relative scroll delta / absolute scroll offset, and
/// which stream state slices mutated.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamCommandResult<SubKey = ()> {
    pub handled: bool,
    pub scroll_target: Option<StreamScrollTarget<SubKey>>,
    pub scroll_delta: Option<f32>,
    pub scroll_to_y: Option<f32>,
    pub focus_changed: bool,
    pub selection_changed: bool,
    pub jump_restored: bool,
}

impl<SubKey> Default for StreamCommandResult<SubKey> {
    fn default() -> Self {
        Self {
            handled: false,
            scroll_target: None,
            scroll_delta: None,
            scroll_to_y: None,
            focus_changed: false,
            selection_changed: false,
            jump_restored: false,
        }
    }
}

/// Canonical stream + nested-tree navigation commands executed uniformly across flat and nested
/// [`VirtualStream`] views (`j`/`k`, `J`/`K`, `h`/`l`, `gg`/`G`, `t`/`b`, `Ctrl+o`/`Ctrl+i`, `T`,
/// scroll/page, and selection).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NestedStreamCommand {
    Stream(StreamCommand),
    NestParent,
    NestChild,
    NestRoot,
    NestExpandSubtree,
    NextNested,
    PrevNested,
    JumpToNestedPost,
}

impl NestedStreamCommand {
    /// Parses a canonical `STREAM_ACTION_*` identifier into a [`NestedStreamCommand`].
    pub fn from_action_name(action: &str) -> Option<Self> {
        if let Some(cmd) = StreamCommand::from_action_name(action) {
            return Some(Self::Stream(cmd));
        }
        match action {
            STREAM_ACTION_NEST_PARENT => Some(Self::NestParent),
            STREAM_ACTION_NEST_CHILD => Some(Self::NestChild),
            STREAM_ACTION_NEST_ROOT => Some(Self::NestRoot),
            STREAM_ACTION_NEST_EXPAND_SUBTREE => Some(Self::NestExpandSubtree),
            STREAM_ACTION_NEXT_NESTED => Some(Self::NextNested),
            STREAM_ACTION_PREV_NESTED => Some(Self::PrevNested),
            STREAM_ACTION_JUMP_TO_NESTED_POST => Some(Self::JumpToNestedPost),
            _ => None,
        }
    }

    /// Returns the canonical `STREAM_ACTION_*` identifier for this command.
    pub const fn action_name(&self) -> &'static str {
        match self {
            Self::Stream(cmd) => cmd.action_name(),
            Self::NestParent => STREAM_ACTION_NEST_PARENT,
            Self::NestChild => STREAM_ACTION_NEST_CHILD,
            Self::NestRoot => STREAM_ACTION_NEST_ROOT,
            Self::NestExpandSubtree => STREAM_ACTION_NEST_EXPAND_SUBTREE,
            Self::NextNested => STREAM_ACTION_NEXT_NESTED,
            Self::PrevNested => STREAM_ACTION_PREV_NESTED,
            Self::JumpToNestedPost => STREAM_ACTION_JUMP_TO_NESTED_POST,
        }
    }
}

/// Structured outcome returned by [`VirtualStream::execute_inline_nested_command`] and
/// [`VirtualStream::execute_flat_nested_command`].
#[derive(Debug, Clone, PartialEq)]
pub struct NestedStreamOutcome<SubKey = ()> {
    /// `true` when the command was recognized and handled (even if it was a boundary no-op).
    pub handled: bool,
    /// `true` when focus, selection, scroll offset, or inline expansion state mutated.
    pub changed: bool,
    /// Resulting post-layout scroll alignment target (root or nested `sub_key`), if any.
    pub scroll_target: Option<StreamScrollTarget<SubKey>>,
    /// Relative scroll delta for `ScrollUp`/`ScrollDown`/`PageUp`/`PageDown`.
    pub scroll_delta: Option<f32>,
    /// Absolute scroll offset restored by `JumpBack`/`JumpForward`.
    pub scroll_to_y: Option<f32>,
    /// `true` when `NestChild` lazily expanded direct replies in `reply_tree`.
    pub expanded_children: bool,
    /// `true` when selection state mutated.
    pub selection_changed: bool,
    /// `true` when `JumpBack`/`JumpForward` restored a history entry.
    pub jump_restored: bool,
    /// Non-local `item_key` resolved by `JumpToNestedPost` when not present in `item_keys`,
    /// allowing the caller to open a cross-thread or permalink tab.
    pub jump_target_not_local: Option<u64>,
}

impl<SubKey> Default for NestedStreamOutcome<SubKey> {
    fn default() -> Self {
        Self {
            handled: false,
            changed: false,
            scroll_target: None,
            scroll_delta: None,
            scroll_to_y: None,
            expanded_children: false,
            selection_changed: false,
            jump_restored: false,
            jump_target_not_local: None,
        }
    }
}

impl<SubKey> From<StreamCommandResult<SubKey>> for NestedStreamOutcome<SubKey> {
    fn from(res: StreamCommandResult<SubKey>) -> Self {
        let changed = res.focus_changed
            || res.selection_changed
            || res.jump_restored
            || res.scroll_delta.is_some()
            || res.scroll_to_y.is_some();
        Self {
            handled: res.handled,
            changed,
            scroll_target: res.scroll_target,
            scroll_delta: res.scroll_delta,
            scroll_to_y: res.scroll_to_y,
            expanded_children: false,
            selection_changed: res.selection_changed,
            jump_restored: res.jump_restored,
            jump_target_not_local: None,
        }
    }
}

/// Read-only neighbor indices for a flat-indexed nested tree where every visible node occupies a
/// root slot `0..len` in [`VirtualStream`] (e.g., Reddit threaded comments with OP at index `0`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FlatTreeNeighbors {
    pub parent_idx: Option<usize>,
    pub first_child_idx: Option<usize>,
    pub prev_sibling_idx: Option<usize>,
    pub next_sibling_idx: Option<usize>,
}

/// Read-only tree-neighbor oracle for flat-indexed nested streams.
pub trait FlatNestedTree {
    fn neighbors(&self, idx: usize) -> Option<FlatTreeNeighbors>;
    fn last_top_level_idx(&self) -> Option<usize>;
}

/// Small read-only adapter bridging a plugin's `SubKey` type (e.g. `NestedPath` in `ChanCore` or
/// `XSubKey` in `XCore`) with [`VirtualStream::execute_inline_nested_command`].
pub trait InlineNestedAdapter<SubKey> {
    /// Extracts the active [`NestedPath`] slice (`len >= 2`) from `sub`, if it addresses an
    /// inline-nested reply node.
    fn nested_path<'a>(&self, sub: &'a SubKey) -> Option<&'a [u64]>;

    /// Constructs a `SubKey` representing the inline-nested reply at `path` (`len >= 2`).
    fn make_nested_sub_key(&self, path: NestedPath) -> Option<SubKey>;

    /// Returns candidate direct child IDs to lazily auto-expand beneath `parent_path` on
    /// `NestChild` (`l`) when no children are currently expanded.
    fn lazy_child_targets(&self, _root_idx: usize, _parent_path: &[u64]) -> Vec<u64> {
        Vec::new()
    }

    /// Resolves the canonical target `item_key` to jump to on `JumpToNestedPost` (`T`) from the
    /// current `sub_focus`. Defaults to the leaf ID of [`Self::nested_path`].
    fn jump_target_key(&self, _root_idx: usize, sub: &SubKey) -> Option<u64> {
        self.nested_path(sub).and_then(|p| p.last().copied())
    }

    /// Returns `true` when `NestChild` (`l`) is allowed to step from the current `sub_focus`.
    fn can_step_into_child(&self, _sub: Option<&SubKey>) -> bool {
        true
    }

    /// Returns `true` when `NestExpandSubtree` (`L`) should deduplicate visited post IDs across
    /// paths during a single BFS expansion pass (prevents combinatorial blowup on DAG quote graphs
    /// such as Chan threads). Defaults to `true`.
    fn deduplicate_subtree_expansion_ids(&self) -> bool {
        true
    }
}

/// Ready-made [`InlineNestedAdapter`] for `VirtualStream<NestedPath>` with an optional lazy-child
/// target resolver closure.
pub struct InlineNestedPathAdapter<F = fn(usize, &[u64]) -> Vec<u64>> {
    lazy_targets: F,
}

impl InlineNestedPathAdapter<fn(usize, &[u64]) -> Vec<u64>> {
    pub fn new() -> Self {
        Self {
            lazy_targets: |_, _| Vec::new(),
        }
    }
}

impl Default for InlineNestedPathAdapter<fn(usize, &[u64]) -> Vec<u64>> {
    fn default() -> Self {
        Self::new()
    }
}

impl<F> InlineNestedPathAdapter<F>
where
    F: Fn(usize, &[u64]) -> Vec<u64>,
{
    pub fn with_lazy_targets(lazy_targets: F) -> Self {
        Self { lazy_targets }
    }
}

impl<F> InlineNestedAdapter<NestedPath> for InlineNestedPathAdapter<F>
where
    F: Fn(usize, &[u64]) -> Vec<u64>,
{
    fn nested_path<'a>(&self, sub: &'a NestedPath) -> Option<&'a [u64]> {
        (sub.len() >= 2).then_some(sub.as_slice())
    }

    fn make_nested_sub_key(&self, path: NestedPath) -> Option<NestedPath> {
        (path.len() >= 2).then_some(path)
    }

    fn lazy_child_targets(&self, root_idx: usize, parent_path: &[u64]) -> Vec<u64> {
        (self.lazy_targets)(root_idx, parent_path)
    }
}

/// Pending post-layout scroll alignment or boundary-snap target tracked across two-phase
/// virtualization stabilization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamScrollTarget<SubKey = ()> {
    FocusStep {
        index: usize,
        sub_key: Option<SubKey>,
        is_down: bool,
    },
    FocusBody {
        index: usize,
        sub_key: Option<SubKey>,
        is_down: bool,
    },
    AlignEdge {
        index: usize,
        sub_key: Option<SubKey>,
        align_top: bool,
    },
    AlignBody {
        index: usize,
        sub_key: Option<SubKey>,
        align_top: bool,
    },
    SnapStart,
    SnapEnd,
}

/// Post-toggle viewport stabilization request queued when an item's inline media or collapsible
/// body expands or collapses, evaluated once the next layout pass settles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamPostLayoutCheck<SubKey = ()> {
    ExpandedMedia {
        index: usize,
        item_key: u64,
        sub_key: Option<SubKey>,
        attachment_idx: usize,
        is_expanded: bool,
    },
    ExpandedCard {
        index: usize,
        item_key: u64,
        sub_key: Option<SubKey>,
    },
    CollapsedCard {
        index: usize,
        item_key: u64,
        sub_key: Option<SubKey>,
    },
}

/// Snapshot of scroll offset, viewport bounds, and content height supplied to [`VirtualStream::on_scrolled`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollViewportMetrics {
    pub scroll_y: f32,
    pub viewport_y: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub content_height: f32,
}

/// Outcome of processing a viewport scroll update on [`VirtualStream`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrollUpdateOutcome<SubKey = ()> {
    /// `false` when the scroll event fell inside the sub-pixel deadband and required no state update.
    pub accepted: bool,
    /// `true` when user scrolling moved `focused_idx` to keep focus clamped inside the viewport.
    pub focus_clamped: bool,
    /// Pending Phase-2 stabilization target to re-verify once newly mounted items lay out.
    pub realign_target: Option<StreamScrollTarget<SubKey>>,
}

/// Per-tab set of user-marked root cards within a [`VirtualStream`] targeted for selective
/// stream filtering (`Selected (N)`) or multi-card `StreamScreenshot` capture, distinct from
/// single-card keyboard focus.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamSelection {
    pub selected_keys: BTreeSet<u64>,
    pub selected_only: bool,
}

impl StreamSelection {
    pub fn is_empty(&self) -> bool {
        self.selected_keys.is_empty()
    }

    pub fn len(&self) -> usize {
        self.selected_keys.len()
    }

    pub fn contains(&self, root_key: u64) -> bool {
        self.selected_keys.contains(&clamp_stream_item_key(root_key))
    }

    /// Toggles `root_key` in `selected_keys`, returning `true` if now selected and `false` if unmarked.
    /// Automatically disables `selected_only` if the last marked card is unmarked.
    pub fn toggle(&mut self, root_key: u64) -> bool {
        let key = clamp_stream_item_key(root_key);
        if self.selected_keys.remove(&key) {
            if self.selected_keys.is_empty() {
                self.selected_only = false;
            }
            false
        } else {
            self.selected_keys.insert(key);
            true
        }
    }

    /// Clears `selected_keys` and resets `selected_only` to `false`, returning `true` if any
    /// selection or filter state changed.
    pub fn clear(&mut self) -> bool {
        let changed = !self.selected_keys.is_empty() || self.selected_only;
        self.selected_keys.clear();
        self.selected_only = false;
        changed
    }

    /// Deterministic `u64` fingerprint of `selected_keys` and `selected_only` (`0` when empty and unfiltered).
    pub fn state_hash(&self) -> u64 {
        if self.selected_keys.is_empty() && !self.selected_only {
            return 0;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        5u8.hash(&mut h);
        self.selected_only.hash(&mut h);
        self.selected_keys.len().hash(&mut h);
        for &k in &self.selected_keys {
            k.hash(&mut h);
        }
        h.finish()
    }
}

/// Ordered sequence of item keys from a root stream card (`len == 1`) down through inline-expanded
/// replies or quotes (`len >= 2`), uniquely identifying a card at any nesting depth.
pub type NestedPath = Vec<u64>;

/// Default maximum inline reply nesting depth (`12` levels beneath root, `path.len() <= 13`).
pub const DEFAULT_MAX_INLINE_REPLY_DEPTH: usize = 12;

/// Default hard cap on newly expanded nodes per single `NestExpandSubtree` (`L`) BFS pass so
/// viral threads or dense quote DAGs can never freeze layout or blow up vertical scroll height.
pub const DEFAULT_MAX_FULL_SUBTREE_EXPANSION_NODES: usize = 150;

/// Outcome of toggling a single `(parent_path, target_id)` edge inside an [`InlineReplyTree`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineToggleOutcome {
    Expanded(NestedPath),
    Collapsed { pruned_prefix: NestedPath },
    Rejected,
}

impl InlineToggleOutcome {
    pub fn is_expanded(&self) -> bool {
        matches!(self, Self::Expanded(_))
    }
}

/// Outcome of expanding or collapsing a batch of inline reply targets at a root or nested path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineBatchOutcome {
    pub expanded: bool,
    pub collapsed: bool,
    pub pruned_prefix: Option<NestedPath>,
}

/// Shared cycle-free, depth-capped inline reply expansion tree inside [`VirtualStream`], owning
/// ordered `(parent_path, target_id)` edges, `user_collapsed` suppression of automatic seeding,
/// `auto_seeded` tracking, and pre-order depth-first cursor transitions (`c`, `C`, `J`, `K`, `d`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineReplyTree {
    expanded_edges: Vec<(NestedPath, u64)>,
    user_collapsed: HashSet<(NestedPath, u64)>,
    auto_seeded: HashSet<(NestedPath, u64)>,
    max_depth: usize,
    sort_children: bool,
    prevent_ancestor_cycles_on_single: bool,
}

impl Default for InlineReplyTree {
    fn default() -> Self {
        Self::new()
    }
}

impl InlineReplyTree {
    pub fn new() -> Self {
        Self::with_config(DEFAULT_MAX_INLINE_REPLY_DEPTH, true, false)
    }

    pub fn with_config(
        max_depth: usize,
        sort_children: bool,
        prevent_ancestor_cycles_on_single: bool,
    ) -> Self {
        Self {
            expanded_edges: Vec::new(),
            user_collapsed: HashSet::new(),
            auto_seeded: HashSet::new(),
            max_depth: max_depth.max(1),
            sort_children,
            prevent_ancestor_cycles_on_single,
        }
    }

    pub fn max_depth(&self) -> usize {
        self.max_depth
    }

    pub fn max_path_len(&self) -> usize {
        self.max_depth.saturating_add(1)
    }

    pub fn is_empty(&self) -> bool {
        self.expanded_edges.is_empty()
    }

    pub fn len(&self) -> usize {
        self.expanded_edges.len()
    }

    pub fn edges(&self) -> &[(NestedPath, u64)] {
        &self.expanded_edges
    }

    pub fn clear(&mut self) {
        self.expanded_edges.clear();
        self.user_collapsed.clear();
        self.auto_seeded.clear();
    }

    pub fn clear_edges_only(&mut self) {
        self.expanded_edges.clear();
        self.auto_seeded.clear();
    }

    pub fn contains_edge(&self, parent_path: &[u64], target_id: u64) -> bool {
        self.expanded_edges
            .iter()
            .any(|(p, t)| p.as_slice() == parent_path && *t == target_id)
    }

    pub fn is_user_collapsed(&self, parent_path: &[u64], target_id: u64) -> bool {
        self.user_collapsed
            .iter()
            .any(|(p, t)| p.as_slice() == parent_path && *t == target_id)
    }

    pub fn clear_user_collapsed(&mut self) {
        self.user_collapsed.clear();
    }

    pub fn has_children_at(&self, parent_path: &[u64]) -> bool {
        self.expanded_edges
            .iter()
            .any(|(p, _)| p.as_slice() == parent_path)
    }

    pub fn has_any_under_root(&self, root_id: u64) -> bool {
        self.expanded_edges
            .iter()
            .any(|(p, _)| p.first().copied() == Some(root_id))
    }

    pub fn can_push_child(
        &self,
        parent_path: &[u64],
        target_id: u64,
        prevent_ancestor_cycle: bool,
    ) -> bool {
        if parent_path.is_empty() || parent_path.len() >= self.max_path_len() {
            return false;
        }
        if parent_path.last().copied() == Some(target_id) {
            return false;
        }
        if prevent_ancestor_cycle && parent_path.contains(&target_id) {
            return false;
        }
        true
    }

    pub fn retain_edges(&mut self, mut keep: impl FnMut(&[u64], u64) -> bool) {
        self.expanded_edges
            .retain(|(p, t)| keep(p.as_slice(), *t));
        self.auto_seeded.retain(|(p, t)| keep(p.as_slice(), *t));
    }

    /// Returns the ordered, deduplicated child IDs expanded directly beneath `parent_path`.
    pub fn children_at(&self, parent_path: &[u64]) -> Vec<u64> {
        if parent_path.is_empty() || parent_path.len() >= self.max_path_len() {
            return Vec::new();
        }
        let mut children = Vec::new();
        for (p, target_id) in &self.expanded_edges {
            if p.as_slice() == parent_path
                && self.can_push_child(
                    parent_path,
                    *target_id,
                    self.prevent_ancestor_cycles_on_single,
                )
                && !children.contains(target_id)
            {
                children.push(*target_id);
            }
        }
        if self.sort_children {
            children.sort_unstable();
        }
        children
    }

    /// Collects all expanded [`NestedPath`]s (`len >= 2`) beneath `root_id` in pre-order DFS order.
    pub fn dfs_paths(&self, root_id: u64) -> Vec<NestedPath> {
        fn walk(tree: &InlineReplyTree, current: NestedPath, out: &mut Vec<NestedPath>) {
            for child_id in tree.children_at(&current) {
                let mut next = Vec::with_capacity(current.len() + 1);
                next.extend_from_slice(&current);
                next.push(child_id);
                out.push(next.clone());
                walk(tree, next, out);
            }
        }

        let mut out = Vec::new();
        if !self.expanded_edges.is_empty() {
            walk(self, vec![root_id], &mut out);
        }
        out
    }

    /// Toggles a single `(parent_path, target_id)` edge, pruning deeper descendants on collapse and
    /// tracking `user_collapsed`.
    pub fn toggle_single(&mut self, parent_path: NestedPath, target_id: u64) -> InlineToggleOutcome {
        if self.contains_edge(&parent_path, target_id) {
            let mut prefix = parent_path.clone();
            prefix.push(target_id);
            self.user_collapsed.insert((parent_path.clone(), target_id));
            self.auto_seeded.remove(&(parent_path.clone(), target_id));
            self.expanded_edges
                .retain(|(p, t)| !p.starts_with(&prefix) && !(p == &parent_path && *t == target_id));
            self.auto_seeded.retain(|(p, _)| !p.starts_with(&prefix));
            return InlineToggleOutcome::Collapsed {
                pruned_prefix: prefix,
            };
        }
        if !self.can_push_child(
            &parent_path,
            target_id,
            self.prevent_ancestor_cycles_on_single,
        ) {
            return InlineToggleOutcome::Rejected;
        }
        let mut child_path = parent_path.clone();
        child_path.push(target_id);
        self.user_collapsed.remove(&(parent_path.clone(), target_id));
        self.expanded_edges.push((parent_path, target_id));
        InlineToggleOutcome::Expanded(child_path)
    }

    /// Collapses all expanded edges rooted at `root_id`, recording direct children in `user_collapsed`.
    pub fn collapse_root(&mut self, root_id: u64) -> bool {
        let root_path = vec![root_id];
        let mut had_any = false;
        for (p, t) in &self.expanded_edges {
            if p.first().copied() == Some(root_id) {
                had_any = true;
                if p.as_slice() == root_path.as_slice() {
                    self.user_collapsed.insert((root_path.clone(), *t));
                }
            }
        }
        if had_any {
            self.expanded_edges
                .retain(|(p, _)| p.first().copied() != Some(root_id));
            self.auto_seeded
                .retain(|(p, _)| p.first().copied() != Some(root_id));
        }
        had_any
    }

    /// Collapses all expanded edges beneath `target_path`, recording direct children in `user_collapsed`.
    pub fn collapse_subtree(&mut self, target_path: &[u64]) -> bool {
        if target_path.is_empty() {
            return false;
        }
        let mut had_any = false;
        for (p, t) in &self.expanded_edges {
            if p.starts_with(target_path) {
                had_any = true;
                if p.as_slice() == target_path {
                    self.user_collapsed.insert((target_path.to_vec(), *t));
                }
            }
        }
        if had_any {
            self.expanded_edges
                .retain(|(p, _)| !p.starts_with(target_path));
            self.auto_seeded
                .retain(|(p, _)| !p.starts_with(target_path));
        }
        had_any
    }

    /// Appends cycle-free (`!parent_path.contains(&target)`), depth-valid `targets` beneath
    /// `parent_path`, clearing `user_collapsed` for any newly added edge.
    pub fn expand_targets(
        &mut self,
        parent_path: NestedPath,
        targets: impl IntoIterator<Item = u64>,
    ) -> bool {
        if parent_path.is_empty() || parent_path.len() >= self.max_path_len() {
            return false;
        }
        let mut deduped = Vec::new();
        for target_id in targets {
            if self.can_push_child(&parent_path, target_id, true)
                && !self.contains_edge(&parent_path, target_id)
                && !deduped.contains(&target_id)
            {
                deduped.push(target_id);
            }
        }
        if self.sort_children {
            deduped.sort_unstable();
        }
        let added = !deduped.is_empty();
        for target_id in deduped {
            self.user_collapsed
                .remove(&(parent_path.clone(), target_id));
            self.expanded_edges.push((parent_path.clone(), target_id));
        }
        added
    }

    /// Toggles all direct inline replies under `root_id` (`c` on root card): collapses the entire
    /// tree under `root_id` if any edge is currently open, otherwise expands `targets` at depth 1.
    pub fn toggle_root_targets(
        &mut self,
        root_id: u64,
        targets: impl IntoIterator<Item = u64>,
    ) -> InlineBatchOutcome {
        if self.collapse_root(root_id) {
            return InlineBatchOutcome {
                expanded: false,
                collapsed: true,
                pruned_prefix: Some(vec![root_id]),
            };
        }
        let added = self.expand_targets(vec![root_id], targets);
        InlineBatchOutcome {
            expanded: added,
            collapsed: false,
            pruned_prefix: None,
        }
    }

    /// Toggles direct inline sub-replies beneath `target_path` (`C` on focused root or nested card):
    /// collapses all descendants under `target_path` if any child edge is open, otherwise expands
    /// cycle-free `targets`.
    pub fn toggle_subtree_targets(
        &mut self,
        target_path: NestedPath,
        targets: impl IntoIterator<Item = u64>,
    ) -> InlineBatchOutcome {
        if self.collapse_subtree(&target_path) {
            return InlineBatchOutcome {
                expanded: false,
                collapsed: true,
                pruned_prefix: Some(target_path),
            };
        }
        let added = self.expand_targets(target_path, targets);
        InlineBatchOutcome {
            expanded: added,
            collapsed: false,
            pruned_prefix: None,
        }
    }

    /// Seeds an automatic inline reply edge `(parent_path, target_id)` unless `user_collapsed`
    /// contains it or the edge would violate depth/cycle constraints.
    pub fn seed_auto_edge(&mut self, parent_path: NestedPath, target_id: u64) -> bool {
        if self.is_user_collapsed(&parent_path, target_id) {
            return false;
        }
        if !self.can_push_child(&parent_path, target_id, true) {
            return false;
        }
        if self.contains_edge(&parent_path, target_id) {
            return false;
        }
        self.expanded_edges
            .push((parent_path.clone(), target_id));
        self.auto_seeded.insert((parent_path, target_id));
        true
    }

    /// Removes all automatically seeded edges (e.g. when switching a thread from nested to flat
    /// display mode), returning `true` if any edges were removed.
    pub fn clear_auto_seeded(&mut self) -> bool {
        if self.auto_seeded.is_empty() {
            return false;
        }
        let auto_set = std::mem::take(&mut self.auto_seeded);
        let before = self.expanded_edges.len();
        self.expanded_edges.retain(|edge| !auto_set.contains(edge));
        self.expanded_edges.len() != before
    }

    /// Computes the next (`forward == true`, `J`) or previous (`forward == false`, `K`) nested path
    /// in pre-order DFS under `root_id`, wrapping cleanly through `None` (the root card).
    /// Returns `None` if no nested replies are open beneath `root_id`.
    pub fn step_dfs(
        &self,
        root_id: u64,
        current_path: Option<&[u64]>,
        forward: bool,
    ) -> Option<Option<NestedPath>> {
        let dfs = self.dfs_paths(root_id);
        if dfs.is_empty() {
            return None;
        }
        let next = if forward {
            match current_path {
                None => dfs.first().cloned(),
                Some(cur) => {
                    if let Some(pos) = dfs.iter().position(|p| p.as_slice() == cur) {
                        dfs.get(pos + 1).cloned()
                    } else {
                        dfs.first().cloned()
                    }
                }
            }
        } else {
            match current_path {
                None => dfs.last().cloned(),
                Some(cur) => {
                    if let Some(pos) = dfs.iter().position(|p| p.as_slice() == cur) {
                        if pos > 0 {
                            dfs.get(pos - 1).cloned()
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                }
            }
        };
        Some(next)
    }

    /// Dismisses/collapses `focused_path` (`len >= 2`) and all deeper descendants (`d`), marking
    /// `(parent_path, leaf_id)` in `user_collapsed` and returning the replacement focus path:
    /// next sibling -> previous sibling -> parent nested path (`len >= 2`) -> `None` (root card).
    pub fn dismiss_at_path(&mut self, focused_path: &[u64]) -> Option<Option<NestedPath>> {
        if focused_path.len() < 2 {
            return None;
        }
        let leaf_id = *focused_path.last()?;
        let parent_path = focused_path[..focused_path.len() - 1].to_vec();
        if !self.contains_edge(&parent_path, leaf_id) {
            return None;
        }
        let siblings = self.children_at(&parent_path);
        let sib_pos = siblings.iter().position(|&id| id == leaf_id)?;

        let _ = self.toggle_single(parent_path.clone(), leaf_id);

        let next_focus = if let Some(&next_sib) = siblings.get(sib_pos + 1) {
            let mut next = parent_path;
            next.push(next_sib);
            Some(next)
        } else if let Some(prev_idx) = sib_pos.checked_sub(1)
            && let Some(&prev_sib) = siblings.get(prev_idx)
        {
            let mut prev = parent_path;
            prev.push(prev_sib);
            Some(prev)
        } else if parent_path.len() > 1 {
            Some(parent_path)
        } else {
            None
        };

        Some(next_focus)
    }

    /// Steps one nesting level up from `current_path` (`h` / `stream_nest_parent`):
    /// - `None` or `len < 2` (already at root card): returns `None` (safe no-op).
    /// - `len == 2` (`[root, child]`): returns `Some(None)` (focus returns to root card).
    /// - `len > 2` (`[root, ..., parent, child]`): returns `Some(Some([root, ..., parent]))`.
    pub fn step_parent(&self, current_path: Option<&[u64]>) -> Option<Option<NestedPath>> {
        let path = current_path?;
        if path.len() < 2 {
            return None;
        }
        if path.len() == 2 {
            Some(None)
        } else {
            Some(Some(path[..path.len() - 1].to_vec()))
        }
    }

    /// Jumps straight back to the root stream card from any inline-nested depth (`H` /
    /// `stream_nest_root`):
    /// - `None` or `len < 2` (already at root card): returns `None` (safe no-op).
    /// - `len >= 2`: returns `Some(None)` (clears `sub_focus` back to root card).
    pub fn step_root(&self, current_path: Option<&[u64]>) -> Option<Option<NestedPath>> {
        let path = current_path?;
        if path.len() < 2 {
            return None;
        }
        Some(None)
    }

    /// Recursively expands all already-loaded descendants beneath `current_path` (or `[root_id]`
    /// when `current_path` is `None`) in breadth-first order (`L` / `stream_nest_expand_subtree`).
    ///
    /// Strictly local-only (uses `targets_fn`), bounded by `self.max_path_len()` and
    /// `max_new_nodes`, and when `deduplicate_ids` is `true` records visited node IDs per pass so
    /// diamond quote graphs (e.g. Chan DAGs) expand each descendant at most once on its shortest
    /// path without combinatorial blowup.
    ///
    /// Returns the number of newly added edges (`0` when already fully expanded or no children).
    pub fn expand_full_subtree(
        &mut self,
        root_id: u64,
        current_path: Option<&[u64]>,
        max_new_nodes: usize,
        deduplicate_ids: bool,
        mut targets_fn: impl FnMut(&[u64]) -> Vec<u64>,
    ) -> usize {
        if max_new_nodes == 0 {
            return 0;
        }
        let start_path: NestedPath = match current_path {
            Some(p) if !p.is_empty() => p.to_vec(),
            _ => vec![root_id],
        };
        let mut visited_ids: HashSet<u64> = HashSet::new();
        if deduplicate_ids {
            for &id in &start_path {
                visited_ids.insert(id);
            }
        }
        let mut queue: std::collections::VecDeque<NestedPath> = std::collections::VecDeque::new();
        queue.push_back(start_path);

        let mut added_count: usize = 0;
        while let Some(parent_path) = queue.pop_front() {
            if added_count >= max_new_nodes {
                break;
            }
            if parent_path.len() >= self.max_path_len() {
                continue;
            }
            let existing = self.children_at(&parent_path);
            for &cid in &existing {
                if deduplicate_ids {
                    visited_ids.insert(cid);
                }
                let mut child_path = parent_path.clone();
                child_path.push(cid);
                queue.push_back(child_path);
            }

            let raw_targets = targets_fn(&parent_path);
            if raw_targets.is_empty() {
                continue;
            }
            let remaining = max_new_nodes.saturating_sub(added_count);
            if remaining == 0 {
                break;
            }
            let mut to_add: Vec<u64> = Vec::new();
            for tid in raw_targets {
                if to_add.len() >= remaining {
                    break;
                }
                if parent_path.contains(&tid) || self.contains_edge(&parent_path, tid) {
                    continue;
                }
                if deduplicate_ids && !visited_ids.insert(tid) {
                    continue;
                }
                if !to_add.contains(&tid) {
                    to_add.push(tid);
                }
            }
            if to_add.is_empty() {
                continue;
            }
            let before_len = self.expanded_edges.len();
            let _ = self.expand_targets(parent_path.clone(), to_add.clone());
            let delta = self.expanded_edges.len().saturating_sub(before_len);
            added_count = added_count.saturating_add(delta);
            for cid in to_add {
                if self.contains_edge(&parent_path, cid) {
                    let mut child_path = parent_path.clone();
                    child_path.push(cid);
                    queue.push_back(child_path);
                }
            }
        }
        added_count
    }

    /// Steps one nesting level deeper into the first direct inline child of `current_path`
    /// (or `[root_id]` when `current_path` is `None`) (`l` / `stream_nest_child`).
    ///
    /// If direct children are already expanded beneath the target path, returns `Some((child_path, false))`.
    /// Otherwise invokes `targets_fn(&parent_path)` to lazily auto-expand direct replies and returns
    /// `Some((child_path, true))` if at least one cycle-free, depth-valid child was added.
    pub fn step_first_child(
        &mut self,
        root_id: u64,
        current_path: Option<&[u64]>,
        targets_fn: impl FnOnce(&[u64]) -> Vec<u64>,
    ) -> Option<(NestedPath, bool)> {
        let parent_path: NestedPath = match current_path {
            Some(p) if !p.is_empty() => p.to_vec(),
            _ => vec![root_id],
        };
        if let Some(&first_id) = self.children_at(&parent_path).first() {
            let mut child = parent_path;
            child.push(first_id);
            return Some((child, false));
        }
        let targets = targets_fn(&parent_path);
        if targets.is_empty() {
            return None;
        }
        let expanded = self.expand_targets(parent_path.clone(), targets);
        if !expanded {
            return None;
        }
        let first_id = *self.children_at(&parent_path).first()?;
        let mut child = parent_path;
        child.push(first_id);
        Some((child, true))
    }

    /// Steps to the next (`forward == true`, `j`) or previous (`forward == false`, `k`) sibling
    /// sharing the same parent path as `current_path`, clamping at the first/last sibling boundary
    /// (returns `None` when already at the boundary or `current_path.len() < 2`).
    pub fn step_sibling(&self, current_path: &[u64], forward: bool) -> Option<NestedPath> {
        if current_path.len() < 2 {
            return None;
        }
        let leaf_id = *current_path.last()?;
        let parent_path = &current_path[..current_path.len() - 1];
        let siblings = self.children_at(parent_path);
        let pos = siblings.iter().position(|&id| id == leaf_id)?;
        let next_id = if forward {
            siblings.get(pos + 1).copied()?
        } else {
            siblings.get(pos.checked_sub(1)?).copied()?
        };
        let mut next = parent_path.to_vec();
        next.push(next_id);
        Some(next)
    }

    /// Deterministic `u64` fingerprint of active `expanded_edges` (`0` when empty).
    pub fn state_hash(&self) -> u64 {
        if self.expanded_edges.is_empty() {
            return 0;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        6u8.hash(&mut h);
        self.expanded_edges.len().hash(&mut h);
        for (p, t) in &self.expanded_edges {
            p.hash(&mut h);
            t.hash(&mut h);
        }
        h.finish()
    }
}

/// Self-validating item-index-space viewport band `(start_ratio, end_ratio)` in `0.0..=1.0`,
/// paired with the scroll geometry (`for_scroll_y`, `for_viewport_h`, `for_content_h`) it was
/// computed for so stale bands are automatically ignored whenever `scroll_y` or viewport/content
/// dimensions change without a fresh per-card bounds pass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportIndexBand {
    pub start_ratio: f32,
    pub end_ratio: f32,
    pub for_scroll_y: f32,
    pub for_viewport_h: f32,
    pub for_content_h: f32,
}

/// Toolkit-free state for a windowed vertical sequence of cards or items, tracking root and
/// optional intra-card `SubKey` focus, root-card `StreamSelection`, `InlineReplyTree`, per-path
/// `active_attachments`, `StreamJumpList`, scroll metrics with sub-pixel deadband filtering,
/// symmetrical viewport focus clamping, and pending two-phase scroll stabilization targets.
#[derive(Debug, Clone)]
pub struct VirtualStream<SubKey = ()> {
    pub focused_idx: usize,
    pub sub_focus: Option<SubKey>,
    pub selection: StreamSelection,
    pub reply_tree: InlineReplyTree,
    pub active_attachments: HashMap<NestedPath, usize>,
    pub jump_list: StreamJumpList<SubKey>,
    pub scroll_y: f32,
    pub viewport_y: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub grid_inner_width: Option<f32>,
    pub content_height: f32,
    /// Optional self-validating item-index-space viewport band derived from per-card pixel bounds
    /// so the `ThreadMinimap` viewport rectangle aligns 1:1 with item-index-plotted ticks and the
    /// focused-post indicator even under variable card heights.
    pub viewport_index_band: Option<ViewportIndexBand>,
    pub suppress_next_scroll_focus_clamp: bool,
    pub pending_scroll_realign: Option<StreamScrollTarget<SubKey>>,
    pub pending_post_layout_check: Option<StreamPostLayoutCheck<SubKey>>,
    pub pending_layout_check_seq: u64,
    pub expanded_media: HashSet<StreamItemKey<SubKey>>,
    pub zoomed_media: HashSet<StreamItemKey<SubKey>>,
    pub expanded_bodies: HashSet<StreamItemKey<SubKey>>,
    pub revealed_sensitive_media: HashSet<StreamItemKey<SubKey>>,
    pub expanded_filter_stubs: BTreeSet<u64>,
    pub revealed_spoiler_items: BTreeSet<u64>,
    pub reveal_all_spoilers: bool,
}

impl<SubKey: Eq + Hash> PartialEq for VirtualStream<SubKey> {
    fn eq(&self, other: &Self) -> bool {
        self.focused_idx == other.focused_idx
            && self.sub_focus == other.sub_focus
            && self.selection == other.selection
            && self.reply_tree == other.reply_tree
            && self.active_attachments == other.active_attachments
            && self.jump_list == other.jump_list
            && self.scroll_y == other.scroll_y
            && self.viewport_y == other.viewport_y
            && self.viewport_width == other.viewport_width
            && self.viewport_height == other.viewport_height
            && self.grid_inner_width == other.grid_inner_width
            && self.content_height == other.content_height
            && self.viewport_index_band == other.viewport_index_band
            && self.suppress_next_scroll_focus_clamp == other.suppress_next_scroll_focus_clamp
            && self.pending_scroll_realign == other.pending_scroll_realign
            && self.pending_post_layout_check == other.pending_post_layout_check
            && self.expanded_media == other.expanded_media
            && self.zoomed_media == other.zoomed_media
            && self.expanded_bodies == other.expanded_bodies
            && self.revealed_sensitive_media == other.revealed_sensitive_media
            && self.expanded_filter_stubs == other.expanded_filter_stubs
            && self.revealed_spoiler_items == other.revealed_spoiler_items
            && self.reveal_all_spoilers == other.reveal_all_spoilers
    }
}

impl<SubKey> Default for VirtualStream<SubKey> {
    fn default() -> Self {
        Self::new()
    }
}

impl<SubKey> VirtualStream<SubKey> {
    pub fn new() -> Self {
        Self {
            focused_idx: 0,
            sub_focus: None,
            selection: StreamSelection::default(),
            reply_tree: InlineReplyTree::default(),
            active_attachments: HashMap::new(),
            jump_list: StreamJumpList::new(),
            scroll_y: 0.0,
            viewport_y: 48.0,
            viewport_width: 900.0,
            viewport_height: 700.0,
            grid_inner_width: None,
            content_height: 0.0,
            viewport_index_band: None,
            suppress_next_scroll_focus_clamp: false,
            pending_scroll_realign: None,
            pending_post_layout_check: None,
            pending_layout_check_seq: 0,
            expanded_media: HashSet::new(),
            zoomed_media: HashSet::new(),
            expanded_bodies: HashSet::new(),
            revealed_sensitive_media: HashSet::new(),
            expanded_filter_stubs: BTreeSet::new(),
            revealed_spoiler_items: BTreeSet::new(),
            reveal_all_spoilers: false,
        }
    }

    /// Returns the item-index-space viewport band `(start_ratio, end_ratio)` when present and
    /// still valid for the stream's current `scroll_y`, `viewport_height`, and `content_height`.
    pub fn effective_viewport_index_ratios(&self) -> Option<(f32, f32)> {
        let band = self.viewport_index_band?;
        if !band.start_ratio.is_finite() || !band.end_ratio.is_finite() {
            return None;
        }
        if (band.for_scroll_y - self.scroll_y).abs() <= 2.0
            && (band.for_viewport_h - self.viewport_height).abs() <= 2.0
            && (band.for_content_h - self.content_height).abs() <= 16.0
        {
            Some((band.start_ratio, band.end_ratio))
        } else {
            None
        }
    }

    /// Updates outer content viewport dimensions (e.g. on window resize or sidebar resize/toggle)
    /// and clears any previously measured `grid_inner_width` override and cached viewport index
    /// band so geometry immediately reflects the new outer viewport size.
    pub fn set_viewport_size(&mut self, width: f32, height: f32) {
        self.viewport_width = width.max(320.0);
        self.viewport_height = height.max(240.0);
        self.grid_inner_width = None;
        self.viewport_index_band = None;
    }

    /// Computes and applies the focus index and absolute `scroll_y` offset for a minimap
    /// click/scrub `ratio` (`0.0..=1.0`) using measured `content_height` when available (falling
    /// back to `total * avg_item_h`), sets `suppress_next_scroll_focus_clamp = true`, and returns
    /// `(target_idx, target_y)` to emit via `ScrollOp::ScrollToY(target_y)`.
    pub fn scrub_minimap_ratio(&mut self, ratio: f32, total: usize, avg_item_h: f32) -> (usize, f32) {
        self.viewport_index_band = None;
        let Some(target_idx) = crate::MinimapSpec::index_for_ratio_with_len(ratio, total) else {
            self.scroll_y = 0.0;
            self.suppress_next_scroll_focus_clamp = true;
            return (0, 0.0);
        };
        let clamped = if ratio.is_finite() {
            ratio.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.focused_idx = target_idx;
        self.sub_focus = None;
        let vh = if self.viewport_height.is_finite() && self.viewport_height > 0.0 {
            self.viewport_height
        } else {
            700.0
        };
        let effective_h = crate::MinimapSpec::effective_content_height(
            total,
            vh,
            self.content_height,
            avg_item_h,
        );
        let max_scroll = (effective_h - vh).max(0.0);
        let target_y = (clamped * max_scroll).clamp(0.0, max_scroll);
        self.scroll_y = target_y;
        self.suppress_next_scroll_focus_clamp = true;
        (target_idx, target_y)
    }

    /// Returns the usable inner width for a 2D `VirtualGrid`, preferring the toolkit-measured
    /// `grid_inner_width` (which already accounts for scrollbar reservation) when available and
    /// falling back to `viewport_width - 2.0 * padding`.
    pub fn effective_grid_inner_width(&self, padding: f32, min_card_width: f32) -> f32 {
        self.grid_inner_width
            .unwrap_or(self.viewport_width - 2.0 * padding)
            .max(min_card_width)
    }

    /// Returns the active attachment index (`0..attachment_count`) at `path`, defaulting to `0`.
    pub fn active_attachment_at_path(&self, path: &[u64], attachment_count: usize) -> usize {
        if attachment_count <= 1 {
            return 0;
        }
        self.active_attachments
            .get(path)
            .copied()
            .unwrap_or(0)
            .min(attachment_count - 1)
    }

    /// Returns the active attachment index (`0..attachment_count`) on root card `root_key`.
    pub fn active_root_attachment(&self, root_key: u64, attachment_count: usize) -> usize {
        self.active_attachment_at_path(&[root_key], attachment_count)
    }

    /// Sets the active attachment index at `path`, removing the map entry when `attachment_idx == 0`
    /// and returning `true` if the active index changed.
    pub fn set_active_attachment_at_path(
        &mut self,
        path: NestedPath,
        attachment_idx: usize,
    ) -> bool {
        if path.is_empty() {
            return false;
        }
        let prev = self.active_attachments.get(&path).copied().unwrap_or(0);
        if prev == attachment_idx {
            return false;
        }
        if attachment_idx == 0 {
            self.active_attachments.remove(&path);
        } else {
            self.active_attachments.insert(path, attachment_idx);
        }
        true
    }

    /// Cycles the active attachment index (`0..attachment_count`) at `path` forward (`}`) or
    /// backward (`{`) with wrap-around, returning the newly active index when `attachment_count >= 1`.
    pub fn cycle_attachment_at_path(
        &mut self,
        path: NestedPath,
        attachment_count: usize,
        forward: bool,
    ) -> Option<usize> {
        if path.is_empty() || attachment_count == 0 {
            return None;
        }
        if attachment_count == 1 {
            let _ = self.set_active_attachment_at_path(path, 0);
            return Some(0);
        }
        let cur = self.active_attachment_at_path(&path, attachment_count);
        let next = if forward {
            (cur + 1) % attachment_count
        } else {
            cur.checked_sub(1).unwrap_or(attachment_count - 1)
        };
        let _ = self.set_active_attachment_at_path(path, next);
        Some(next)
    }

    /// Retains only `active_attachments` entries whose path satisfies `keep`.
    pub fn retain_active_attachments(&mut self, mut keep: impl FnMut(&[u64]) -> bool) {
        self.active_attachments.retain(|p, _| keep(p.as_slice()));
    }

    pub fn set_post_layout_check(&mut self, check: StreamPostLayoutCheck<SubKey>) {
        self.pending_layout_check_seq = self.pending_layout_check_seq.wrapping_add(1);
        self.pending_post_layout_check = Some(check);
    }

    pub fn selected_keys(&self) -> &BTreeSet<u64> {
        &self.selection.selected_keys
    }

    pub fn selected_keys_mut(&mut self) -> &mut BTreeSet<u64> {
        &mut self.selection.selected_keys
    }

    pub fn selected_count(&self) -> usize {
        self.selection.len()
    }

    pub fn is_selected_only(&self) -> bool {
        self.selection.selected_only
    }

    pub fn set_selected_only(&mut self, enabled: bool) -> bool {
        if self.selection.selected_only != enabled {
            self.selection.selected_only = enabled;
            true
        } else {
            false
        }
    }

    pub fn toggle_selected_only(&mut self) -> bool {
        self.selection.selected_only = !self.selection.selected_only;
        self.selection.selected_only
    }

    pub fn is_card_selected(&self, root_key: u64) -> bool {
        self.selection.contains(root_key)
    }

    pub fn toggle_card_selected(&mut self, root_key: u64) -> bool {
        self.selection.toggle(root_key)
    }

    pub fn toggle_focused_card_selected(&mut self, visible_root_keys: &[u64]) -> Option<(u64, bool)> {
        if visible_root_keys.is_empty() {
            return None;
        }
        let idx = self.focused_idx.min(visible_root_keys.len().saturating_sub(1));
        let key = visible_root_keys[idx];
        let now_selected = self.selection.toggle(key);
        Some((clamp_stream_item_key(key), now_selected))
    }

    pub fn clear_selection(&mut self) -> bool {
        self.selection.clear()
    }

    /// Returns `true` when the collapsed filter stub for `item_key` has been expanded inline.
    pub fn is_filter_stub_expanded(&self, item_key: u64) -> bool {
        self.expanded_filter_stubs
            .contains(&clamp_stream_item_key(item_key))
    }

    /// Toggles inline expansion of the collapsed filter stub for `item_key`, returning `true`
    /// when now expanded and `false` when collapsed back into a stub.
    pub fn toggle_filter_stub_expanded(&mut self, item_key: u64) -> bool {
        let key = clamp_stream_item_key(item_key);
        if self.expanded_filter_stubs.remove(&key) {
            false
        } else {
            self.expanded_filter_stubs.insert(key);
            true
        }
    }

    /// Explicitly sets whether the collapsed filter stub for `item_key` is expanded, returning
    /// `true` if the expansion state changed.
    pub fn set_filter_stub_expanded(&mut self, item_key: u64, expanded: bool) -> bool {
        let key = clamp_stream_item_key(item_key);
        if expanded {
            self.expanded_filter_stubs.insert(key)
        } else {
            self.expanded_filter_stubs.remove(&key)
        }
    }

    /// Collapses all currently expanded filter stubs back to stub rows.
    pub fn clear_expanded_filter_stubs(&mut self) {
        self.expanded_filter_stubs.clear();
    }
}

impl<SubKey: Eq + Hash> VirtualStream<SubKey> {
    pub fn is_attachment_expanded(
        &self,
        item_key: u64,
        sub_key: Option<&SubKey>,
        attachment_idx: usize,
    ) -> bool
    where
        SubKey: Clone,
    {
        let key = StreamItemKey::with_attachment(item_key, sub_key.cloned(), attachment_idx);
        self.expanded_media.contains(&key)
    }

    pub fn is_root_attachment_expanded(&self, item_key: u64, attachment_idx: usize) -> bool {
        self.expanded_media
            .contains(&StreamItemKey::root_attachment(item_key, attachment_idx))
    }

    pub fn is_any_item_attachment_expanded(
        &self,
        item_key: u64,
        sub_key: Option<&SubKey>,
        attachment_count: usize,
    ) -> bool
    where
        SubKey: Clone,
    {
        (0..attachment_count.max(1))
            .any(|idx| self.is_attachment_expanded(item_key, sub_key, idx))
    }

    pub fn is_media_expanded(&self, item_key: u64, sub_key: Option<&SubKey>) -> bool
    where
        SubKey: Clone,
    {
        self.is_attachment_expanded(item_key, sub_key, 0)
    }

    pub fn is_root_media_expanded(&self, item_key: u64) -> bool {
        self.is_root_attachment_expanded(item_key, 0)
    }

    pub fn is_attachment_zoomed(
        &self,
        item_key: u64,
        sub_key: Option<&SubKey>,
        attachment_idx: usize,
    ) -> bool
    where
        SubKey: Clone,
    {
        let key = StreamItemKey::with_attachment(item_key, sub_key.cloned(), attachment_idx);
        self.zoomed_media.contains(&key)
    }

    pub fn is_root_attachment_zoomed(&self, item_key: u64, attachment_idx: usize) -> bool {
        self.zoomed_media
            .contains(&StreamItemKey::root_attachment(item_key, attachment_idx))
    }

    pub fn is_media_zoomed(&self, item_key: u64, sub_key: Option<&SubKey>) -> bool
    where
        SubKey: Clone,
    {
        self.is_attachment_zoomed(item_key, sub_key, 0)
    }

    pub fn is_root_media_zoomed(&self, item_key: u64) -> bool {
        self.is_root_attachment_zoomed(item_key, 0)
    }

    pub fn attachment_expansion_mode(
        &self,
        item_key: u64,
        sub_key: Option<&SubKey>,
        attachment_idx: usize,
    ) -> MediaExpansionMode
    where
        SubKey: Clone,
    {
        let key = StreamItemKey::with_attachment(item_key, sub_key.cloned(), attachment_idx);
        if !self.expanded_media.contains(&key) {
            MediaExpansionMode::Thumbnail
        } else if self.zoomed_media.contains(&key) {
            MediaExpansionMode::FullResolution
        } else {
            MediaExpansionMode::Fit
        }
    }

    pub fn root_attachment_expansion_mode(
        &self,
        item_key: u64,
        attachment_idx: usize,
    ) -> MediaExpansionMode {
        let key = StreamItemKey::root_attachment(item_key, attachment_idx);
        if !self.expanded_media.contains(&key) {
            MediaExpansionMode::Thumbnail
        } else if self.zoomed_media.contains(&key) {
            MediaExpansionMode::FullResolution
        } else {
            MediaExpansionMode::Fit
        }
    }

    pub fn media_expansion_mode(&self, item_key: u64, sub_key: Option<&SubKey>) -> MediaExpansionMode
    where
        SubKey: Clone,
    {
        self.attachment_expansion_mode(item_key, sub_key, 0)
    }

    pub fn root_media_expansion_mode(&self, item_key: u64) -> MediaExpansionMode {
        self.root_attachment_expansion_mode(item_key, 0)
    }

    /// Toggles inline media expansion for `(item_key, sub_key, attachment_idx)` (`Thumbnail ↔ Fit`,
    /// or collapsing `FullResolution` back to `Thumbnail`), returning `true` when now expanded (`Fit`).
    pub fn toggle_attachment_expanded(
        &mut self,
        item_key: u64,
        sub_key: Option<SubKey>,
        attachment_idx: usize,
    ) -> bool {
        let key = StreamItemKey::with_attachment(item_key, sub_key, attachment_idx);
        self.zoomed_media.remove(&key);
        if self.expanded_media.remove(&key) {
            false
        } else {
            self.expanded_media.insert(key);
            true
        }
    }

    /// Toggles inline media expansion (`Thumbnail ↔ Fit`, or collapsing `FullResolution` back to
    /// `Thumbnail`), returning `true` when now expanded (`Fit`) and `false` when collapsed.
    pub fn toggle_media_expanded(&mut self, item_key: u64, sub_key: Option<SubKey>) -> bool {
        self.toggle_attachment_expanded(item_key, sub_key, 0)
    }

    /// Toggles `Fit ↔ FullResolution` (`1:1`) zoom for `(item_key, sub_key, attachment_idx)`
    /// (expanding directly to `FullResolution` if currently a `Thumbnail`), returning the new mode.
    pub fn toggle_attachment_zoom(
        &mut self,
        item_key: u64,
        sub_key: Option<SubKey>,
        attachment_idx: usize,
    ) -> MediaExpansionMode
    where
        SubKey: Clone,
    {
        let key = StreamItemKey::with_attachment(item_key, sub_key, attachment_idx);
        if self.expanded_media.contains(&key) {
            if self.zoomed_media.remove(&key) {
                MediaExpansionMode::Fit
            } else {
                self.zoomed_media.insert(key);
                MediaExpansionMode::FullResolution
            }
        } else {
            self.expanded_media.insert(key.clone());
            self.zoomed_media.insert(key);
            MediaExpansionMode::FullResolution
        }
    }

    /// Toggles `Fit ↔ FullResolution` (`1:1`) zoom for `(item_key, sub_key)` (expanding directly to
    /// `FullResolution` if currently a `Thumbnail`), returning the new [`MediaExpansionMode`].
    pub fn toggle_media_zoom(
        &mut self,
        item_key: u64,
        sub_key: Option<SubKey>,
    ) -> MediaExpansionMode
    where
        SubKey: Clone,
    {
        self.toggle_attachment_zoom(item_key, sub_key, 0)
    }

    pub fn set_attachment_expansion_mode(
        &mut self,
        item_key: u64,
        sub_key: Option<SubKey>,
        attachment_idx: usize,
        mode: MediaExpansionMode,
    ) where
        SubKey: Clone,
    {
        let key = StreamItemKey::with_attachment(item_key, sub_key, attachment_idx);
        match mode {
            MediaExpansionMode::Thumbnail => {
                self.expanded_media.remove(&key);
                self.zoomed_media.remove(&key);
            }
            MediaExpansionMode::Fit => {
                self.expanded_media.insert(key.clone());
                self.zoomed_media.remove(&key);
            }
            MediaExpansionMode::FullResolution => {
                self.expanded_media.insert(key.clone());
                self.zoomed_media.insert(key);
            }
        }
    }

    pub fn set_media_expansion_mode(
        &mut self,
        item_key: u64,
        sub_key: Option<SubKey>,
        mode: MediaExpansionMode,
    ) where
        SubKey: Clone,
    {
        self.set_attachment_expansion_mode(item_key, sub_key, 0, mode);
    }

    pub fn set_attachment_expanded(
        &mut self,
        item_key: u64,
        sub_key: Option<SubKey>,
        attachment_idx: usize,
        expanded: bool,
    ) -> bool {
        let key = StreamItemKey::with_attachment(item_key, sub_key, attachment_idx);
        if expanded {
            self.expanded_media.insert(key)
        } else {
            self.zoomed_media.remove(&key);
            self.expanded_media.remove(&key)
        }
    }

    pub fn set_media_expanded(
        &mut self,
        item_key: u64,
        sub_key: Option<SubKey>,
        expanded: bool,
    ) -> bool {
        self.set_attachment_expanded(item_key, sub_key, 0, expanded)
    }

    /// Expands all `0..attachment_count` attachments on `(item_key, sub_key)` if any attachment is
    /// currently unexpanded (`true`), or collapses all `0..attachment_count` attachments back to
    /// `Thumbnail` when all are already expanded (`false`).
    pub fn toggle_all_item_attachments_expanded(
        &mut self,
        item_key: u64,
        sub_key: Option<SubKey>,
        attachment_count: usize,
    ) -> bool
    where
        SubKey: Clone,
    {
        if attachment_count == 0 {
            return false;
        }
        let all_expanded = (0..attachment_count)
            .all(|idx| self.is_attachment_expanded(item_key, sub_key.as_ref(), idx));
        let target_expanded = !all_expanded;
        for idx in 0..attachment_count {
            let _ = self.set_attachment_expanded(item_key, sub_key.clone(), idx, target_expanded);
        }
        target_expanded
    }

    pub fn clear_expanded_media(&mut self) {
        self.expanded_media.clear();
        self.zoomed_media.clear();
    }

    pub fn is_body_expanded(&self, item_key: u64, sub_key: Option<&SubKey>) -> bool
    where
        SubKey: Clone,
    {
        let key = StreamItemKey::new(item_key, sub_key.cloned());
        self.expanded_bodies.contains(&key)
    }

    pub fn is_root_body_expanded(&self, item_key: u64) -> bool {
        self.expanded_bodies.contains(&StreamItemKey::root(item_key))
    }

    /// Toggles tall-body expansion for `(item_key, sub_key)`, returning `true` when now expanded
    /// and `false` when collapsed.
    pub fn toggle_body_expanded(&mut self, item_key: u64, sub_key: Option<SubKey>) -> bool {
        let key = StreamItemKey::new(item_key, sub_key);
        if self.expanded_bodies.remove(&key) {
            false
        } else {
            self.expanded_bodies.insert(key);
            true
        }
    }

    pub fn set_body_expanded(
        &mut self,
        item_key: u64,
        sub_key: Option<SubKey>,
        expanded: bool,
    ) -> bool {
        let key = StreamItemKey::new(item_key, sub_key);
        if expanded {
            self.expanded_bodies.insert(key)
        } else {
            self.expanded_bodies.remove(&key)
        }
    }

    pub fn set_all_bodies_expanded(
        &mut self,
        root_keys: impl IntoIterator<Item = u64>,
        expanded: bool,
    ) {
        for raw_key in root_keys {
            self.set_body_expanded(raw_key, None, expanded);
        }
    }

    pub fn clear_expanded_bodies(&mut self) {
        self.expanded_bodies.clear();
    }

    pub fn is_sensitive_revealed(&self, item_key: u64, sub_key: Option<&SubKey>) -> bool
    where
        SubKey: Clone,
    {
        let key = StreamItemKey::new(item_key, sub_key.cloned());
        self.revealed_sensitive_media.contains(&key)
    }

    pub fn reveal_sensitive_media(&mut self, item_key: u64, sub_key: Option<SubKey>) -> bool {
        self.revealed_sensitive_media
            .insert(StreamItemKey::new(item_key, sub_key))
    }

    pub fn toggle_sensitive_revealed(&mut self, item_key: u64, sub_key: Option<SubKey>) -> bool {
        let key = StreamItemKey::new(item_key, sub_key);
        if self.revealed_sensitive_media.remove(&key) {
            false
        } else {
            self.revealed_sensitive_media.insert(key);
            true
        }
    }

    pub fn clear_revealed_sensitive_media(&mut self) {
        self.revealed_sensitive_media.clear();
    }

    /// Returns `true` when spoiler text/blocks on `item_key` are keyboard-revealed (either via
    /// per-item toggle or tab-wide [`Self::reveal_all_spoilers`] unless individually re-hidden).
    pub fn is_spoiler_revealed(&self, item_key: u64) -> bool {
        self.reveal_all_spoilers ^ self.revealed_spoiler_items.contains(&item_key)
    }

    /// Toggles spoiler reveal state for `item_key` and returns the new effective revealed state.
    pub fn toggle_spoiler_revealed(&mut self, item_key: u64) -> bool {
        if !self.revealed_spoiler_items.remove(&item_key) {
            self.revealed_spoiler_items.insert(item_key);
        }
        self.is_spoiler_revealed(item_key)
    }

    /// Toggles tab-wide spoiler reveal, clearing per-item overrides, and returns the new state.
    pub fn toggle_all_spoilers(&mut self) -> bool {
        self.reveal_all_spoilers = !self.reveal_all_spoilers;
        self.revealed_spoiler_items.clear();
        self.reveal_all_spoilers
    }

    /// Prunes `active_attachments`, `expanded_media`, `zoomed_media`, `expanded_bodies`, and
    /// `revealed_sensitive_media` for any nested path starting with `prefix` (where `map_sub_path`
    /// extracts the nested path from `SubKey`).
    pub fn prune_nested_prefix_state(
        &mut self,
        prefix: &[u64],
        map_sub_path: impl Fn(&SubKey) -> Option<&[u64]>,
    ) {
        if prefix.is_empty() {
            return;
        }
        self.active_attachments
            .retain(|p, _| !p.starts_with(prefix));
        let keep_key = |k: &StreamItemKey<SubKey>| match &k.sub_key {
            Some(sub) => map_sub_path(sub).is_none_or(|p| !p.starts_with(prefix)),
            None => true,
        };
        self.expanded_media.retain(&keep_key);
        self.zoomed_media.retain(&keep_key);
        self.expanded_bodies.retain(&keep_key);
        self.revealed_sensitive_media.retain(&keep_key);
    }

    /// Computes a deterministic, order-independent `u64` fingerprint of `expanded_media`,
    /// `zoomed_media`, `expanded_bodies`, `revealed_sensitive_media`, `expanded_filter_stubs`,
    /// `selection`, and `reply_tree` suitable for geometry and virtual-row cache invalidation
    /// (`0` when all are empty/default).
    pub fn expansion_state_hash(&self) -> u64 {
        let sel_h = self.selection.state_hash();
        let tree_h = self.reply_tree.state_hash();
        let att_empty = self.active_attachments.is_empty();
        let stubs_empty = self.expanded_filter_stubs.is_empty();
        let spoilers_default = !self.reveal_all_spoilers && self.revealed_spoiler_items.is_empty();
        if self.expanded_media.is_empty()
            && self.zoomed_media.is_empty()
            && self.expanded_bodies.is_empty()
            && self.revealed_sensitive_media.is_empty()
            && sel_h == 0
            && tree_h == 0
            && att_empty
            && stubs_empty
            && spoilers_default
        {
            return 0;
        }
        fn hash_set_order_independent<K: Hash>(tag: u8, set: &HashSet<K>) -> u64 {
            let mut xor_acc = 0u64;
            let mut sum_acc = 0u64;
            for item in set {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                tag.hash(&mut h);
                item.hash(&mut h);
                let val = h.finish();
                xor_acc ^= val;
                sum_acc = sum_acc.wrapping_add(val);
            }
            let mut out = std::collections::hash_map::DefaultHasher::new();
            tag.hash(&mut out);
            set.len().hash(&mut out);
            xor_acc.hash(&mut out);
            sum_acc.hash(&mut out);
            out.finish()
        }

        let mut att_xor = 0u64;
        let mut att_sum = 0u64;
        for (p, idx) in &self.active_attachments {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            7u8.hash(&mut h);
            p.hash(&mut h);
            idx.hash(&mut h);
            let v = h.finish();
            att_xor ^= v;
            att_sum = att_sum.wrapping_add(v);
        }

        let stubs_h = if stubs_empty {
            0u64
        } else {
            let mut sh = std::collections::hash_map::DefaultHasher::new();
            8u8.hash(&mut sh);
            self.expanded_filter_stubs.len().hash(&mut sh);
            for &sid in &self.expanded_filter_stubs {
                sid.hash(&mut sh);
            }
            sh.finish()
        };

        let spoilers_h = if spoilers_default {
            0u64
        } else {
            let mut sph = std::collections::hash_map::DefaultHasher::new();
            9u8.hash(&mut sph);
            self.reveal_all_spoilers.hash(&mut sph);
            self.revealed_spoiler_items.len().hash(&mut sph);
            for &sid in &self.revealed_spoiler_items {
                sid.hash(&mut sph);
            }
            sph.finish()
        };

        let media_h = hash_set_order_independent(1, &self.expanded_media);
        let body_h = hash_set_order_independent(2, &self.expanded_bodies);
        let zoom_h = hash_set_order_independent(3, &self.zoomed_media);
        let sens_h = hash_set_order_independent(4, &self.revealed_sensitive_media);
        let mut combined = std::collections::hash_map::DefaultHasher::new();
        media_h.hash(&mut combined);
        body_h.hash(&mut combined);
        zoom_h.hash(&mut combined);
        sens_h.hash(&mut combined);
        sel_h.hash(&mut combined);
        tree_h.hash(&mut combined);
        stubs_h.hash(&mut combined);
        spoilers_h.hash(&mut combined);
        self.active_attachments.len().hash(&mut combined);
        att_xor.hash(&mut combined);
        att_sum.hash(&mut combined);
        combined.finish()
    }

    /// Computes a deterministic `u64` fingerprint of all geometry-affecting stream state
    /// (`expansion_state_hash()` and `selection.state_hash()`), explicitly excluding transient
    /// keyboard `sub_focus` / `focused_idx`, scroll/viewport offsets, and thumbnail arrival maps
    /// so `MeasuredLayoutCache` stays stable across focus moves and background thumbnail loads
    /// (`0` when all geometry-affecting state is default).
    pub fn layout_geometry_hash(&self) -> u64 {
        let exp_h = self.expansion_state_hash();
        let sel_h = self.selection.state_hash();
        if exp_h == 0 && sel_h == 0 {
            return 0;
        }
        let mut h = std::collections::hash_map::DefaultHasher::new();
        0x4c47_u16.hash(&mut h);
        exp_h.hash(&mut h);
        sel_h.hash(&mut h);
        h.finish()
    }
}

impl VirtualStream<NestedPath> {
    /// Steps `self.sub_focus` forward (`J`) or backward (`K`) across open inline replies under
    /// `root_id` in pre-order DFS, returning `None` when no nested replies are open.
    pub fn step_inline_reply_dfs(
        &mut self,
        root_id: u64,
        forward: bool,
    ) -> Option<Option<NestedPath>> {
        let next = self
            .reply_tree
            .step_dfs(root_id, self.sub_focus.as_deref(), forward)?;
        self.sub_focus = next.clone();
        Some(next)
    }

    /// Dismisses the currently focused inline nested reply (`d`), pruning its subtree and media /
    /// attachment state and advancing `self.sub_focus` to the next sibling, previous sibling,
    /// parent nested card, or `None` (root card).
    pub fn dismiss_focused_inline_reply(&mut self) -> Option<Option<NestedPath>> {
        let cur = self.sub_focus.clone()?;
        let next_focus = self.reply_tree.dismiss_at_path(&cur)?;
        self.prune_nested_prefix_state(&cur, |s| Some(s.as_slice()));
        self.sub_focus = next_focus.clone();
        Some(next_focus)
    }
}

impl<SubKey> VirtualStream<SubKey> {
    /// Clamps `focused_idx` into `0..len` (clearing `sub_focus` if `focused_idx` changed or `len == 0`).
    pub fn clamp_focus_index(&mut self, len: usize) {
        if len == 0 {
            self.focused_idx = 0;
            self.sub_focus = None;
        } else if self.focused_idx >= len {
            self.focused_idx = len - 1;
            self.sub_focus = None;
        }
    }

    /// Directly focuses `index` (and optional `sub_key`), returning `true` if focus changed.
    pub fn set_focus(&mut self, index: usize, sub_key: Option<SubKey>) -> bool
    where
        SubKey: PartialEq,
    {
        let changed = self.focused_idx != index || self.sub_focus != sub_key;
        self.focused_idx = index;
        self.sub_focus = sub_key;
        changed
    }

    /// Steps focus forward to the next item (or intra-card `SubKey` in pre-order DFS when
    /// `sub_items` is supplied), returning the [`StreamScrollTarget`] to scroll into view.
    pub fn navigate_next(
        &mut self,
        len: usize,
        sub_items: Option<&dyn Fn(usize) -> Vec<SubKey>>,
    ) -> Option<StreamScrollTarget<SubKey>>
    where
        SubKey: Clone + PartialEq,
    {
        if len == 0 {
            return None;
        }
        self.clamp_focus_index(len);
        if let Some(get_subs) = sub_items {
            let subs = get_subs(self.focused_idx);
            match &self.sub_focus {
                None => {
                    if let Some(first_sub) = subs.first().cloned() {
                        self.sub_focus = Some(first_sub.clone());
                        return Some(StreamScrollTarget::FocusStep {
                            index: self.focused_idx,
                            sub_key: Some(first_sub),
                            is_down: true,
                        });
                    }
                    if self.focused_idx + 1 < len {
                        self.focused_idx += 1;
                        self.sub_focus = None;
                        return Some(StreamScrollTarget::FocusStep {
                            index: self.focused_idx,
                            sub_key: None,
                            is_down: true,
                        });
                    }
                    Some(StreamScrollTarget::SnapEnd)
                }
                Some(cur_sub) => {
                    if let Some(pos) = subs.iter().position(|s| s == cur_sub)
                        && let Some(next_sub) = subs.get(pos + 1).cloned()
                    {
                        self.sub_focus = Some(next_sub.clone());
                        return Some(StreamScrollTarget::FocusStep {
                            index: self.focused_idx,
                            sub_key: Some(next_sub),
                            is_down: true,
                        });
                    }
                    if self.focused_idx + 1 < len {
                        self.focused_idx += 1;
                        self.sub_focus = None;
                        return Some(StreamScrollTarget::FocusStep {
                            index: self.focused_idx,
                            sub_key: None,
                            is_down: true,
                        });
                    }
                    Some(StreamScrollTarget::SnapEnd)
                }
            }
        } else {
            self.sub_focus = None;
            if self.focused_idx + 1 < len {
                self.focused_idx += 1;
                Some(StreamScrollTarget::FocusStep {
                    index: self.focused_idx,
                    sub_key: None,
                    is_down: true,
                })
            } else {
                Some(StreamScrollTarget::SnapEnd)
            }
        }
    }

    /// Steps focus backward to the previous item (or intra-card `SubKey` in reverse pre-order DFS
    /// when `sub_items` is supplied), returning the [`StreamScrollTarget`] to scroll into view.
    pub fn navigate_prev(
        &mut self,
        len: usize,
        sub_items: Option<&dyn Fn(usize) -> Vec<SubKey>>,
    ) -> Option<StreamScrollTarget<SubKey>>
    where
        SubKey: Clone + PartialEq,
    {
        if len == 0 {
            return None;
        }
        self.clamp_focus_index(len);
        if let Some(get_subs) = sub_items {
            if let Some(ref cur_sub) = self.sub_focus {
                let subs = get_subs(self.focused_idx);
                if let Some(pos) = subs.iter().position(|s| s == cur_sub)
                    && pos > 0
                    && let Some(prev_sub) = subs.get(pos - 1).cloned()
                {
                    self.sub_focus = Some(prev_sub.clone());
                    return Some(StreamScrollTarget::FocusStep {
                        index: self.focused_idx,
                        sub_key: Some(prev_sub),
                        is_down: false,
                    });
                }
                self.sub_focus = None;
                return Some(StreamScrollTarget::FocusStep {
                    index: self.focused_idx,
                    sub_key: None,
                    is_down: false,
                });
            }
            if self.focused_idx > 0 {
                self.focused_idx -= 1;
                let prev_subs = get_subs(self.focused_idx);
                self.sub_focus = prev_subs.last().cloned();
                return Some(StreamScrollTarget::FocusStep {
                    index: self.focused_idx,
                    sub_key: self.sub_focus.clone(),
                    is_down: false,
                });
            }
            Some(StreamScrollTarget::SnapStart)
        } else {
            self.sub_focus = None;
            if self.focused_idx > 0 {
                self.focused_idx -= 1;
                Some(StreamScrollTarget::FocusStep {
                    index: self.focused_idx,
                    sub_key: None,
                    is_down: false,
                })
            } else {
                Some(StreamScrollTarget::SnapStart)
            }
        }
    }

    /// Cycles intra-card `sub_focus` forward (`is_down == true`: `None -> Some(first) -> ... -> Some(last) -> None`)
    /// or backward (`is_down == false`: `None -> Some(last) -> ... -> Some(first) -> None`) within the
    /// currently focused root item `focused_idx`, returning `None` when `sub_items` is empty.
    pub fn navigate_sub_focus(
        &mut self,
        sub_items: &[SubKey],
        is_down: bool,
    ) -> Option<StreamScrollTarget<SubKey>>
    where
        SubKey: Clone + PartialEq,
    {
        if sub_items.is_empty() {
            return None;
        }
        let next_sub = if is_down {
            match &self.sub_focus {
                None => sub_items.first().cloned(),
                Some(cur) => {
                    if let Some(pos) = sub_items.iter().position(|s| s == cur) {
                        if pos + 1 < sub_items.len() {
                            sub_items.get(pos + 1).cloned()
                        } else {
                            None
                        }
                    } else {
                        sub_items.first().cloned()
                    }
                }
            }
        } else {
            match &self.sub_focus {
                None => sub_items.last().cloned(),
                Some(cur) => {
                    if let Some(pos) = sub_items.iter().position(|s| s == cur) {
                        if pos > 0 {
                            sub_items.get(pos - 1).cloned()
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                }
            }
        };
        self.sub_focus = next_sub.clone();
        Some(StreamScrollTarget::FocusStep {
            index: self.focused_idx,
            sub_key: next_sub,
            is_down,
        })
    }

    /// Returns a [`StreamScrollTarget::AlignEdge`] targeting the currently focused root item (or
    /// active intra-card `sub_focus`).
    pub fn align_focused(&self, align_top: bool) -> StreamScrollTarget<SubKey>
    where
        SubKey: Clone,
    {
        StreamScrollTarget::AlignEdge {
            index: self.focused_idx,
            sub_key: self.sub_focus.clone(),
            align_top,
        }
    }

    /// Returns a [`StreamScrollTarget::AlignBody`] targeting only the main body container of the
    /// currently focused root item (or active intra-card `sub_focus`), excluding nested child cards.
    pub fn align_focused_body(&self, align_top: bool) -> StreamScrollTarget<SubKey>
    where
        SubKey: Clone,
    {
        StreamScrollTarget::AlignBody {
            index: self.focused_idx,
            sub_key: self.sub_focus.clone(),
            align_top,
        }
    }

    /// Jumps focus to the first item (`0`) and snaps `scroll_y` to the top (`0.0`).
    pub fn navigate_top(&mut self, len: usize) -> Option<StreamScrollTarget<SubKey>> {
        if len == 0 {
            return None;
        }
        self.focused_idx = 0;
        self.sub_focus = None;
        self.scroll_y = 0.0;
        self.viewport_index_band = None;
        self.pending_scroll_realign = None;
        self.suppress_next_scroll_focus_clamp = true;
        Some(StreamScrollTarget::SnapStart)
    }

    /// Jumps focus to the last item (`len - 1`) and snaps `scroll_y` to the bottom.
    pub fn navigate_bottom(&mut self, len: usize) -> Option<StreamScrollTarget<SubKey>> {
        if len == 0 {
            return None;
        }
        self.focused_idx = len - 1;
        self.sub_focus = None;
        self.scroll_y = self
            .content_height
            .max(self.viewport_height)
            .max(1_000_000.0);
        self.viewport_index_band = None;
        self.pending_scroll_realign = None;
        self.suppress_next_scroll_focus_clamp = true;
        Some(StreamScrollTarget::SnapEnd)
    }

    /// Executes a canonical [`StreamCommand`] against this stream's current `item_keys` slice
    /// (with `scroll_step_px` used for `ScrollUp`/`ScrollDown`), updating focus, jump history,
    /// scroll offset, and selection state consistently across all stream hosts.
    pub fn execute_command(
        &mut self,
        cmd: StreamCommand,
        item_keys: &[u64],
        scroll_step_px: f32,
    ) -> StreamCommandResult<SubKey>
    where
        SubKey: Clone + PartialEq,
    {
        self.execute_command_with_count(cmd, None, item_keys, scroll_step_px)
    }

    /// Executes a canonical [`StreamCommand`] with an optional Vim-style [`crate::CountPrefix`].
    ///
    /// - `Top` / `Bottom` with `Some(count)` performs a 1-based absolute jump clamped to `1..=len`
    ///   and records the departure in [`StreamJumpList`].
    /// - `Next` / `Prev`, `ScrollUp` / `ScrollDown`, `PageUp` / `PageDown`, and
    ///   `JumpBack` / `JumpForward` scale or repeat by `count.unwrap_or(1)`.
    pub fn execute_command_with_count(
        &mut self,
        cmd: StreamCommand,
        count: Option<u32>,
        item_keys: &[u64],
        scroll_step_px: f32,
    ) -> StreamCommandResult<SubKey>
    where
        SubKey: Clone + PartialEq,
    {
        let repeats = count.unwrap_or(1).max(1);
        match cmd {
            StreamCommand::ClearSelection => {
                let selection_changed = self.clear_selection();
                return StreamCommandResult {
                    handled: true,
                    selection_changed,
                    ..Default::default()
                };
            }
            StreamCommand::ToggleSelectedOnly => {
                let selection_changed = if !self.is_selected_only() && self.selected_count() == 0 {
                    false
                } else {
                    let _ = self.toggle_selected_only();
                    true
                };
                return StreamCommandResult {
                    handled: true,
                    selection_changed,
                    ..Default::default()
                };
            }
            StreamCommand::ScrollUp
            | StreamCommand::ScrollDown
            | StreamCommand::PageUp
            | StreamCommand::PageDown => {
                let step = if scroll_step_px.is_finite() && scroll_step_px > 0.0 {
                    scroll_step_px
                } else {
                    80.0
                };
                let base_delta = match cmd {
                    StreamCommand::ScrollUp => -step,
                    StreamCommand::ScrollDown => step,
                    StreamCommand::PageUp => -stream_page_scroll_delta(self.viewport_height),
                    StreamCommand::PageDown => stream_page_scroll_delta(self.viewport_height),
                    _ => 0.0,
                };
                let delta = base_delta * (repeats as f32);
                let next_y = (self.scroll_y + delta).max(0.0);
                self.scroll_y = if self.content_height > self.viewport_height {
                    next_y.min((self.content_height - self.viewport_height).max(0.0))
                } else {
                    next_y
                };
                self.viewport_index_band = None;
                self.suppress_next_scroll_focus_clamp = false;
                return StreamCommandResult {
                    handled: true,
                    scroll_delta: Some(delta),
                    ..Default::default()
                };
            }
            _ => {}
        }

        let len = item_keys.len();
        if len == 0 {
            return StreamCommandResult {
                handled: true,
                ..Default::default()
            };
        }

        let prev_idx = self.focused_idx;
        let prev_sub = self.sub_focus.clone();
        self.clamp_focus_index(len);

        match cmd {
            StreamCommand::ToggleSelection => {
                let selection_changed = self.toggle_focused_card_selected(item_keys).is_some();
                let focus_changed = self.focused_idx != prev_idx || self.sub_focus != prev_sub;
                StreamCommandResult {
                    handled: true,
                    focus_changed,
                    selection_changed,
                    ..Default::default()
                }
            }
            StreamCommand::Next => {
                let scroll_target = if repeats <= 1 {
                    self.navigate_next(len, None)
                } else {
                    let target = self
                        .focused_idx
                        .saturating_add(repeats as usize)
                        .min(len.saturating_sub(1));
                    self.focused_idx = target;
                    self.sub_focus = None;
                    Some(StreamScrollTarget::FocusStep {
                        index: target,
                        sub_key: None,
                        is_down: true,
                    })
                };
                let focus_changed = self.focused_idx != prev_idx || self.sub_focus != prev_sub;
                StreamCommandResult {
                    handled: true,
                    scroll_target,
                    focus_changed,
                    ..Default::default()
                }
            }
            StreamCommand::Prev => {
                let scroll_target = if repeats <= 1 {
                    self.navigate_prev(len, None)
                } else {
                    let target = self.focused_idx.saturating_sub(repeats as usize);
                    self.focused_idx = target;
                    self.sub_focus = None;
                    Some(StreamScrollTarget::FocusStep {
                        index: target,
                        sub_key: None,
                        is_down: false,
                    })
                };
                let focus_changed = self.focused_idx != prev_idx || self.sub_focus != prev_sub;
                StreamCommandResult {
                    handled: true,
                    scroll_target,
                    focus_changed,
                    ..Default::default()
                }
            }
            StreamCommand::Top | StreamCommand::Bottom if count.is_some() => {
                let target = (repeats as usize)
                    .saturating_sub(1)
                    .min(len.saturating_sub(1));
                if (self.focused_idx != target || self.sub_focus.is_some())
                    && let Some(&cur_key) = item_keys.get(self.focused_idx)
                {
                    self.jump_list.record_jump(StreamJumpEntry::new(
                        cur_key,
                        self.sub_focus.clone(),
                        self.scroll_y,
                    ));
                }
                self.focused_idx = target;
                self.sub_focus = None;
                let focus_changed = self.focused_idx != prev_idx || self.sub_focus != prev_sub;
                StreamCommandResult {
                    handled: true,
                    scroll_target: Some(StreamScrollTarget::AlignEdge {
                        index: target,
                        sub_key: None,
                        align_top: true,
                    }),
                    focus_changed,
                    ..Default::default()
                }
            }
            StreamCommand::Top => {
                if (self.focused_idx > 0 || self.sub_focus.is_some())
                    && let Some(&cur_key) = item_keys.get(self.focused_idx)
                {
                    self.jump_list.record_jump(StreamJumpEntry::new(
                        cur_key,
                        self.sub_focus.clone(),
                        self.scroll_y,
                    ));
                }
                let scroll_target = self.navigate_top(len);
                let focus_changed = self.focused_idx != prev_idx || self.sub_focus != prev_sub;
                StreamCommandResult {
                    handled: true,
                    scroll_target,
                    focus_changed,
                    ..Default::default()
                }
            }
            StreamCommand::Bottom => {
                if (self.focused_idx + 1 < len || self.sub_focus.is_some())
                    && let Some(&cur_key) = item_keys.get(self.focused_idx)
                {
                    self.jump_list.record_jump(StreamJumpEntry::new(
                        cur_key,
                        self.sub_focus.clone(),
                        self.scroll_y,
                    ));
                }
                let scroll_target = self.navigate_bottom(len);
                let focus_changed = self.focused_idx != prev_idx || self.sub_focus != prev_sub;
                StreamCommandResult {
                    handled: true,
                    scroll_target,
                    focus_changed,
                    ..Default::default()
                }
            }
            StreamCommand::AlignTop | StreamCommand::AlignBottom => {
                let align_top = matches!(cmd, StreamCommand::AlignTop);
                let scroll_target = Some(self.align_focused(align_top));
                let focus_changed = self.focused_idx != prev_idx || self.sub_focus != prev_sub;
                StreamCommandResult {
                    handled: true,
                    scroll_target,
                    focus_changed,
                    ..Default::default()
                }
            }
            StreamCommand::JumpBack | StreamCommand::JumpForward => {
                let is_back = matches!(cmd, StreamCommand::JumpBack);
                let mut last_scroll_to_y: Option<f32> = None;
                let mut any_restored = false;
                for _ in 0..repeats {
                    let cur_key = item_keys[self.focused_idx];
                    let cur_entry =
                        StreamJumpEntry::new(cur_key, self.sub_focus.clone(), self.scroll_y);
                    let mut stepped = if is_back {
                        self.jump_list.jump_backward(cur_entry)
                    } else {
                        self.jump_list.jump_forward()
                    };
                    let mut step_restored = false;
                    while let Some(target_entry) = stepped {
                        if let Some(idx) = item_keys
                            .iter()
                            .position(|&k| clamp_stream_item_key(k) == target_entry.item_key)
                        {
                            let _ = self.set_focus(idx, target_entry.sub_key);
                            self.scroll_y = target_entry.scroll_y;
                            self.viewport_index_band = None;
                            self.pending_scroll_realign = None;
                            self.suppress_next_scroll_focus_clamp = true;
                            last_scroll_to_y = Some(target_entry.scroll_y);
                            any_restored = true;
                            step_restored = true;
                            break;
                        }
                        stepped = if is_back {
                            self.jump_list.step_backward_from_cursor()
                        } else {
                            self.jump_list.jump_forward()
                        };
                    }
                    if !step_restored {
                        break;
                    }
                }
                let focus_changed = self.focused_idx != prev_idx || self.sub_focus != prev_sub;
                StreamCommandResult {
                    handled: true,
                    scroll_to_y: last_scroll_to_y,
                    focus_changed,
                    jump_restored: any_restored,
                    ..Default::default()
                }
            }
            StreamCommand::ClearSelection
            | StreamCommand::ToggleSelectedOnly
            | StreamCommand::ScrollUp
            | StreamCommand::ScrollDown
            | StreamCommand::PageUp
            | StreamCommand::PageDown => StreamCommandResult {
                handled: true,
                ..Default::default()
            },
        }
    }

    /// Executes a [`NestedStreamCommand`] on a stream whose nested replies live in
    /// `self.reply_tree` and are addressed via `self.sub_focus` (e.g., `ChanCore` and `XCore`).
    ///
    /// Handles same-level sibling `j`/`k` when focused on a nested node, root-card `j`/`k`,
    /// `gg`/`G` with stale nested-focus clearing and `jump_list` recording, level-wise `h`/`l`
    /// (with lazy child auto-expansion), pre-order DFS `J`/`K` beneath the focused root card,
    /// `T` local jump + `jump_list` push (or `jump_target_not_local` for non-local targets),
    /// and `Ctrl+o`/`Ctrl+i` jump-list restore.
    /// Executes a [`NestedStreamCommand`] with an optional Vim-style [`crate::CountPrefix`].
    pub fn execute_inline_nested_command_with_count(
        &mut self,
        cmd: NestedStreamCommand,
        count: Option<u32>,
        item_keys: &[u64],
        adapter: &impl InlineNestedAdapter<SubKey>,
        scroll_step_px: f32,
    ) -> NestedStreamOutcome<SubKey>
    where
        SubKey: Clone + PartialEq,
    {
        let Some(n) = count else {
            return self.execute_inline_nested_command(cmd, item_keys, adapter, scroll_step_px);
        };
        let repeats = n.max(1);
        match cmd {
            NestedStreamCommand::Stream(
                sc @ (StreamCommand::Top
                | StreamCommand::Bottom
                | StreamCommand::ScrollUp
                | StreamCommand::ScrollDown
                | StreamCommand::PageUp
                | StreamCommand::PageDown
                | StreamCommand::JumpBack
                | StreamCommand::JumpForward),
            ) => self
                .execute_command_with_count(sc, Some(repeats), item_keys, scroll_step_px)
                .into(),
            NestedStreamCommand::Stream(sc @ (StreamCommand::Next | StreamCommand::Prev)) => {
                let in_nested = self
                    .sub_focus
                    .as_ref()
                    .and_then(|s| adapter.nested_path(s))
                    .is_some_and(|p| p.len() >= 2);
                if !in_nested {
                    return self
                        .execute_command_with_count(sc, Some(repeats), item_keys, scroll_step_px)
                        .into();
                }
                let mut combined = NestedStreamOutcome {
                    handled: true,
                    ..Default::default()
                };
                for _ in 0..repeats {
                    let step = self.execute_inline_nested_command(
                        cmd,
                        item_keys,
                        adapter,
                        scroll_step_px,
                    );
                    if !step.changed {
                        break;
                    }
                    combined.changed = true;
                    combined.scroll_target = step.scroll_target.or(combined.scroll_target);
                }
                combined
            }
            NestedStreamCommand::NextNested
            | NestedStreamCommand::PrevNested
            | NestedStreamCommand::NestParent
            | NestedStreamCommand::NestChild => {
                let mut combined = NestedStreamOutcome::default();
                for _ in 0..repeats {
                    let step = self.execute_inline_nested_command(
                        cmd,
                        item_keys,
                        adapter,
                        scroll_step_px,
                    );
                    combined.handled |= step.handled;
                    if !step.changed && !step.expanded_children {
                        break;
                    }
                    combined.changed |= step.changed;
                    combined.expanded_children |= step.expanded_children;
                    combined.scroll_target = step.scroll_target.or(combined.scroll_target);
                }
                combined
            }
            _ => self.execute_inline_nested_command(cmd, item_keys, adapter, scroll_step_px),
        }
    }

    pub fn execute_inline_nested_command(
        &mut self,
        cmd: NestedStreamCommand,
        item_keys: &[u64],
        adapter: &impl InlineNestedAdapter<SubKey>,
        scroll_step_px: f32,
    ) -> NestedStreamOutcome<SubKey>
    where
        SubKey: Clone + PartialEq,
    {
        match cmd {
            NestedStreamCommand::Stream(stream_cmd) => {
                if matches!(stream_cmd, StreamCommand::Next | StreamCommand::Prev)
                    && !item_keys.is_empty()
                    && let Some(cur_path) = self
                        .sub_focus
                        .as_ref()
                        .and_then(|s| adapter.nested_path(s))
                        .map(<[u64]>::to_vec)
                    && cur_path.len() >= 2
                {
                    self.clamp_focus_index(item_keys.len());
                    let forward = stream_cmd == StreamCommand::Next;
                    if let Some(sib_path) = self.reply_tree.step_sibling(&cur_path, forward)
                        && let Some(sib_sub) = adapter.make_nested_sub_key(sib_path)
                    {
                        self.sub_focus = Some(sib_sub.clone());
                        return NestedStreamOutcome {
                            handled: true,
                            changed: true,
                            scroll_target: Some(StreamScrollTarget::FocusBody {
                                index: self.focused_idx,
                                sub_key: Some(sib_sub),
                                is_down: forward,
                            }),
                            ..Default::default()
                        };
                    }
                    return NestedStreamOutcome {
                        handled: true,
                        ..Default::default()
                    };
                }
                self.execute_command(stream_cmd, item_keys, scroll_step_px)
                    .into()
            }
            NestedStreamCommand::NestParent => {
                if item_keys.is_empty() {
                    return NestedStreamOutcome::default();
                }
                self.clamp_focus_index(item_keys.len());
                let Some(cur_path) = self
                    .sub_focus
                    .as_ref()
                    .and_then(|s| adapter.nested_path(s))
                    .map(<[u64]>::to_vec)
                else {
                    return NestedStreamOutcome::default();
                };
                let Some(parent_path_opt) = self.reply_tree.step_parent(Some(&cur_path)) else {
                    return NestedStreamOutcome::default();
                };
                let next_sub = match parent_path_opt {
                    Some(p) => adapter.make_nested_sub_key(p),
                    None => None,
                };
                self.sub_focus = next_sub.clone();
                NestedStreamOutcome {
                    handled: true,
                    changed: true,
                    scroll_target: Some(StreamScrollTarget::FocusBody {
                        index: self.focused_idx,
                        sub_key: next_sub,
                        is_down: false,
                    }),
                    ..Default::default()
                }
            }
            NestedStreamCommand::NestChild => {
                if item_keys.is_empty() || !adapter.can_step_into_child(self.sub_focus.as_ref()) {
                    return NestedStreamOutcome::default();
                }
                self.clamp_focus_index(item_keys.len());
                let Some(&root_key) = item_keys.get(self.focused_idx) else {
                    return NestedStreamOutcome::default();
                };
                let cur_idx = self.focused_idx;
                let cur_path = self
                    .sub_focus
                    .as_ref()
                    .and_then(|s| adapter.nested_path(s))
                    .map(<[u64]>::to_vec);
                let Some((child_path, did_expand)) =
                    self.reply_tree
                        .step_first_child(root_key, cur_path.as_deref(), |parent_slice| {
                            adapter.lazy_child_targets(cur_idx, parent_slice)
                        })
                else {
                    return NestedStreamOutcome::default();
                };
                let Some(child_sub) = adapter.make_nested_sub_key(child_path) else {
                    return NestedStreamOutcome::default();
                };
                self.sub_focus = Some(child_sub.clone());
                NestedStreamOutcome {
                    handled: true,
                    changed: true,
                    expanded_children: did_expand,
                    scroll_target: Some(StreamScrollTarget::FocusBody {
                        index: self.focused_idx,
                        sub_key: Some(child_sub),
                        is_down: true,
                    }),
                    ..Default::default()
                }
            }
            NestedStreamCommand::NestRoot => {
                if item_keys.is_empty() {
                    return NestedStreamOutcome::default();
                }
                self.clamp_focus_index(item_keys.len());
                let Some(cur_path) = self
                    .sub_focus
                    .as_ref()
                    .and_then(|s| adapter.nested_path(s))
                    .map(<[u64]>::to_vec)
                else {
                    return NestedStreamOutcome::default();
                };
                if self.reply_tree.step_root(Some(&cur_path)).is_none() {
                    return NestedStreamOutcome::default();
                }
                self.sub_focus = None;
                NestedStreamOutcome {
                    handled: true,
                    changed: true,
                    scroll_target: Some(StreamScrollTarget::FocusBody {
                        index: self.focused_idx,
                        sub_key: None,
                        is_down: false,
                    }),
                    ..Default::default()
                }
            }
            NestedStreamCommand::NestExpandSubtree => {
                if item_keys.is_empty() || !adapter.can_step_into_child(self.sub_focus.as_ref()) {
                    return NestedStreamOutcome::default();
                }
                self.clamp_focus_index(item_keys.len());
                let Some(&root_key) = item_keys.get(self.focused_idx) else {
                    return NestedStreamOutcome::default();
                };
                let cur_idx = self.focused_idx;
                let cur_path = self
                    .sub_focus
                    .as_ref()
                    .and_then(|s| adapter.nested_path(s))
                    .map(<[u64]>::to_vec);
                let added = self.reply_tree.expand_full_subtree(
                    root_key,
                    cur_path.as_deref(),
                    DEFAULT_MAX_FULL_SUBTREE_EXPANSION_NODES,
                    adapter.deduplicate_subtree_expansion_ids(),
                    |parent_slice| adapter.lazy_child_targets(cur_idx, parent_slice),
                );
                if added == 0 {
                    return NestedStreamOutcome::default();
                }
                NestedStreamOutcome {
                    handled: true,
                    changed: true,
                    expanded_children: true,
                    ..Default::default()
                }
            }
            NestedStreamCommand::NextNested | NestedStreamCommand::PrevNested => {
                if item_keys.is_empty() {
                    return NestedStreamOutcome::default();
                }
                self.clamp_focus_index(item_keys.len());
                let Some(&root_key) = item_keys.get(self.focused_idx) else {
                    return NestedStreamOutcome::default();
                };
                let forward = cmd == NestedStreamCommand::NextNested;
                let cur_path = self
                    .sub_focus
                    .as_ref()
                    .and_then(|s| adapter.nested_path(s))
                    .map(<[u64]>::to_vec);
                let Some(next_path_opt) =
                    self.reply_tree
                        .step_dfs(root_key, cur_path.as_deref(), forward)
                else {
                    return NestedStreamOutcome::default();
                };
                let next_sub = match next_path_opt {
                    Some(p) => adapter.make_nested_sub_key(p),
                    None => None,
                };
                self.sub_focus = next_sub.clone();
                NestedStreamOutcome {
                    handled: true,
                    changed: true,
                    scroll_target: Some(StreamScrollTarget::FocusBody {
                        index: self.focused_idx,
                        sub_key: next_sub,
                        is_down: forward,
                    }),
                    ..Default::default()
                }
            }
            NestedStreamCommand::JumpToNestedPost => {
                if item_keys.is_empty() {
                    return NestedStreamOutcome::default();
                }
                self.clamp_focus_index(item_keys.len());
                let Some(target_key) = self
                    .sub_focus
                    .as_ref()
                    .and_then(|s| adapter.jump_target_key(self.focused_idx, s))
                else {
                    return NestedStreamOutcome::default();
                };
                let clamped_target = clamp_stream_item_key(target_key);
                if let Some(target_idx) = item_keys
                    .iter()
                    .position(|&k| clamp_stream_item_key(k) == clamped_target)
                {
                    if let Some(&origin_key) = item_keys.get(self.focused_idx) {
                        self.jump_list.record_jump(StreamJumpEntry::new(
                            origin_key,
                            self.sub_focus.clone(),
                            self.scroll_y,
                        ));
                    }
                    let _ = self.set_focus(target_idx, None);
                    return NestedStreamOutcome {
                        handled: true,
                        changed: true,
                        scroll_target: Some(StreamScrollTarget::AlignEdge {
                            index: target_idx,
                            sub_key: None,
                            align_top: true,
                        }),
                        ..Default::default()
                    };
                }
                NestedStreamOutcome {
                    handled: false,
                    jump_target_not_local: Some(target_key),
                    ..Default::default()
                }
            }
        }
    }

    /// Executes a [`NestedStreamCommand`] on a flat-indexed nested stream where every visible node
    /// occupies a root slot `0..len` (e.g., Reddit threaded comments with OP at index `0`).
    ///
    /// Handles level-wise sibling `j`/`k`, `h`/`l` parent/child, full-tree visible DFS `J`/`K`,
    /// `G` landing on the last top-level root item (with `jump_list` recording), `gg` top jump,
    /// `Ctrl+o`/`Ctrl+i` jump-list restore, and standard scroll/selection commands.
    /// Executes a flat-indexed [`NestedStreamCommand`] with an optional Vim-style [`crate::CountPrefix`].
    pub fn execute_flat_nested_command_with_count(
        &mut self,
        cmd: NestedStreamCommand,
        count: Option<u32>,
        item_keys: &[u64],
        tree: &impl FlatNestedTree,
        scroll_step_px: f32,
    ) -> NestedStreamOutcome<SubKey>
    where
        SubKey: Clone + PartialEq,
    {
        let Some(n) = count else {
            return self.execute_flat_nested_command(cmd, item_keys, tree, scroll_step_px);
        };
        let repeats = n.max(1);
        match cmd {
            NestedStreamCommand::Stream(
                sc @ (StreamCommand::Top
                | StreamCommand::Bottom
                | StreamCommand::ScrollUp
                | StreamCommand::ScrollDown
                | StreamCommand::PageUp
                | StreamCommand::PageDown
                | StreamCommand::JumpBack
                | StreamCommand::JumpForward),
            ) => self
                .execute_command_with_count(sc, Some(repeats), item_keys, scroll_step_px)
                .into(),
            NestedStreamCommand::Stream(StreamCommand::Next | StreamCommand::Prev)
            | NestedStreamCommand::NextNested
            | NestedStreamCommand::PrevNested
            | NestedStreamCommand::NestParent
            | NestedStreamCommand::NestChild => {
                let mut combined = NestedStreamOutcome::default();
                for _ in 0..repeats {
                    let step =
                        self.execute_flat_nested_command(cmd, item_keys, tree, scroll_step_px);
                    combined.handled |= step.handled;
                    if !step.changed {
                        break;
                    }
                    combined.changed = true;
                    combined.scroll_target = step.scroll_target.or(combined.scroll_target);
                }
                combined
            }
            _ => self.execute_flat_nested_command(cmd, item_keys, tree, scroll_step_px),
        }
    }

    pub fn execute_flat_nested_command(
        &mut self,
        cmd: NestedStreamCommand,
        item_keys: &[u64],
        tree: &impl FlatNestedTree,
        scroll_step_px: f32,
    ) -> NestedStreamOutcome<SubKey>
    where
        SubKey: Clone + PartialEq,
    {
        let len = item_keys.len();
        if len == 0 {
            return match cmd {
                NestedStreamCommand::Stream(sc) => {
                    self.execute_command(sc, item_keys, scroll_step_px).into()
                }
                _ => NestedStreamOutcome::default(),
            };
        }

        match cmd {
            NestedStreamCommand::Stream(StreamCommand::Next | StreamCommand::Prev) => {
                self.clamp_focus_index(len);
                let cur = self.focused_idx;
                let is_down = cmd == NestedStreamCommand::Stream(StreamCommand::Next);
                if let Some(nav) = tree.neighbors(cur) {
                    let target = if is_down {
                        if cur == 0 {
                            nav.first_child_idx
                        } else {
                            nav.next_sibling_idx
                        }
                    } else {
                        nav.prev_sibling_idx.or_else(|| {
                            (cur > 0 && matches!(nav.parent_idx, None | Some(0))).then_some(0)
                        })
                    };
                    if let Some(idx) = target.filter(|&i| i < len) {
                        self.focused_idx = idx;
                        self.sub_focus = None;
                        return NestedStreamOutcome {
                            handled: true,
                            changed: true,
                            scroll_target: Some(StreamScrollTarget::FocusStep {
                                index: idx,
                                sub_key: None,
                                is_down,
                            }),
                            ..Default::default()
                        };
                    }
                }
                NestedStreamOutcome {
                    handled: true,
                    ..Default::default()
                }
            }
            NestedStreamCommand::Stream(StreamCommand::Bottom) => {
                self.clamp_focus_index(len);
                let target = tree
                    .last_top_level_idx()
                    .filter(|&i| i < len)
                    .unwrap_or(0);
                let prev_idx = self.focused_idx;
                let had_sub = self.sub_focus.is_some();
                let changed = prev_idx != target || had_sub;
                if changed && let Some(&cur_key) = item_keys.get(prev_idx) {
                    self.jump_list.record_jump(StreamJumpEntry::new(
                        cur_key,
                        self.sub_focus.clone(),
                        self.scroll_y,
                    ));
                }
                self.focused_idx = target;
                self.sub_focus = None;
                NestedStreamOutcome {
                    handled: true,
                    changed,
                    scroll_target: Some(StreamScrollTarget::FocusStep {
                        index: target,
                        sub_key: None,
                        is_down: true,
                    }),
                    ..Default::default()
                }
            }
            NestedStreamCommand::Stream(other) => {
                self.execute_command(other, item_keys, scroll_step_px)
                    .into()
            }
            NestedStreamCommand::NestParent => {
                self.clamp_focus_index(len);
                if let Some(nav) = tree.neighbors(self.focused_idx)
                    && let Some(parent_idx) = nav.parent_idx.filter(|&i| i < len)
                {
                    self.focused_idx = parent_idx;
                    self.sub_focus = None;
                    return NestedStreamOutcome {
                        handled: true,
                        changed: true,
                        scroll_target: Some(StreamScrollTarget::FocusStep {
                            index: parent_idx,
                            sub_key: None,
                            is_down: false,
                        }),
                        ..Default::default()
                    };
                }
                NestedStreamOutcome::default()
            }
            NestedStreamCommand::NestChild => {
                self.clamp_focus_index(len);
                if let Some(nav) = tree.neighbors(self.focused_idx)
                    && let Some(child_idx) = nav.first_child_idx.filter(|&i| i < len)
                {
                    self.focused_idx = child_idx;
                    self.sub_focus = None;
                    return NestedStreamOutcome {
                        handled: true,
                        changed: true,
                        scroll_target: Some(StreamScrollTarget::FocusStep {
                            index: child_idx,
                            sub_key: None,
                            is_down: true,
                        }),
                        ..Default::default()
                    };
                }
                NestedStreamOutcome::default()
            }
            NestedStreamCommand::NestRoot => {
                self.clamp_focus_index(len);
                let start = self.focused_idx;
                let mut cur = start;
                for _ in 0..len {
                    let Some(nav) = tree.neighbors(cur) else {
                        break;
                    };
                    let Some(parent_idx) = nav.parent_idx.filter(|&i| i < len && i != cur) else {
                        break;
                    };
                    cur = parent_idx;
                }
                if cur != start {
                    self.focused_idx = cur;
                    self.sub_focus = None;
                    return NestedStreamOutcome {
                        handled: true,
                        changed: true,
                        scroll_target: Some(StreamScrollTarget::FocusStep {
                            index: cur,
                            sub_key: None,
                            is_down: false,
                        }),
                        ..Default::default()
                    };
                }
                NestedStreamOutcome::default()
            }
            NestedStreamCommand::NestExpandSubtree => NestedStreamOutcome::default(),
            NestedStreamCommand::NextNested | NestedStreamCommand::PrevNested => {
                self.clamp_focus_index(len);
                let is_next = cmd == NestedStreamCommand::NextNested;
                let cur = self.focused_idx;
                let target = if is_next {
                    (cur + 1).min(len - 1)
                } else {
                    cur.saturating_sub(1)
                };
                if target != cur || self.sub_focus.is_some() {
                    self.focused_idx = target;
                    self.sub_focus = None;
                    NestedStreamOutcome {
                        handled: true,
                        changed: true,
                        scroll_target: Some(StreamScrollTarget::FocusStep {
                            index: target,
                            sub_key: None,
                            is_down: is_next,
                        }),
                        ..Default::default()
                    }
                } else {
                    NestedStreamOutcome {
                        handled: true,
                        ..Default::default()
                    }
                }
            }
            NestedStreamCommand::JumpToNestedPost => NestedStreamOutcome::default(),
        }
    }

    /// Steps focus to the next (`forward == true`) or previous (`forward == false`) index in
    /// ascending `matching_indices` with wrap-around, clearing `sub_focus`.
    pub fn step_search_match(
        &mut self,
        matching_indices: &[usize],
        forward: bool,
    ) -> Option<StreamScrollTarget<SubKey>> {
        let first = *matching_indices.first()?;
        let last = *matching_indices.last()?;
        let cur = self.focused_idx;
        let target_idx = if forward {
            matching_indices
                .iter()
                .copied()
                .find(|&i| i > cur)
                .unwrap_or(first)
        } else {
            matching_indices
                .iter()
                .copied()
                .rfind(|&i| i < cur)
                .unwrap_or(last)
        };
        self.focused_idx = target_idx;
        self.sub_focus = None;
        Some(StreamScrollTarget::AlignEdge {
            index: target_idx,
            sub_key: None,
            align_top: true,
        })
    }

    /// Effective `scroll_y` passed to [`compute_virtual_stream_plan`] so streams pinned near the
    /// bottom (`scroll_y + viewport_height + 60.0 >= content_height`) always mount the tail slice.
    pub fn effective_plan_scroll_y(&self) -> f32 {
        if self.content_height > 0.0
            && self.scroll_y > 0.0
            && self.scroll_y + self.viewport_height + 60.0 >= self.content_height
        {
            f32::MAX
        } else {
            self.scroll_y
        }
    }

    /// Like [`Self::effective_plan_scroll_y`], but guards against stale/unmeasured
    /// `content_height` (e.g. a small loading-placeholder height before the loaded stream's
    /// `content_height` has synced back from the UI scrollable).
    pub fn effective_plan_scroll_y_for_total_height(&self, total_est_h: f32) -> f32 {
        if self.content_height > 0.0
            && self.scroll_y > 0.0
            && self.content_height >= total_est_h * 0.5
            && self.scroll_y + self.viewport_height + 60.0 >= self.content_height
        {
            f32::MAX
        } else {
            self.scroll_y
        }
    }

    /// Computes a [`VirtualStreamPlan`] for `est_heights` using this stream's viewport metrics and
    /// `focused_vis_idx`.
    pub fn plan(&self, est_heights: &[f32], focused_vis_idx: Option<usize>) -> VirtualStreamPlan {
        let total_est_h: f32 = est_heights.iter().copied().sum();
        compute_virtual_stream_plan(
            est_heights,
            self.effective_plan_scroll_y_for_total_height(total_est_h),
            self.viewport_height,
            focused_vis_idx,
        )
    }

    /// Returns `true` when a scroll update is sub-deadband (`< 0.5`px scroll delta and `< 1.0`px
    /// viewport/content dimension delta) away from the top/bottom scroll boundaries and no
    /// two-phase realignment is pending.
    pub fn is_within_scroll_deadband(
        &self,
        new_scroll_y: f32,
        new_viewport_w: f32,
        new_viewport_h: f32,
        new_content_h: f32,
    ) -> bool {
        if self.pending_scroll_realign.is_some() {
            return false;
        }
        let y_unchanged = (self.scroll_y - new_scroll_y).abs() < 0.5;
        let w_unchanged = (self.viewport_width - new_viewport_w).abs() < 1.0;
        let h_unchanged = (self.viewport_height - new_viewport_h).abs() < 1.0;
        let ch_unchanged = (self.content_height - new_content_h).abs() < 1.0;
        if !(y_unchanged && w_unchanged && h_unchanged && ch_unchanged) {
            return false;
        }
        // Never swallow an exact snap onto the top or bottom boundary when previously off-boundary.
        let snapping_top = new_scroll_y <= 0.5 && self.scroll_y > 0.5;
        let max_scroll = (new_content_h - new_viewport_h).max(0.0);
        let snapping_bottom =
            max_scroll > 0.0 && new_scroll_y >= max_scroll - 0.5 && self.scroll_y < max_scroll - 0.5;
        !(snapping_top || snapping_bottom)
    }

    fn build_raw_bounds(
        heights: &[f32],
        card_spacing: f32,
        vertical_padding: f32,
    ) -> (Vec<(usize, f32, f32)>, f32) {
        let pad = vertical_padding.max(0.0);
        let spacing = card_spacing.max(0.0);
        let mut raw_bounds: Vec<(usize, f32, f32)> = Vec::with_capacity(heights.len());
        let mut cursor = pad;
        for (idx, &h) in heights.iter().enumerate() {
            let top = cursor;
            let bottom = cursor + h.max(1.0);
            raw_bounds.push((idx, top, bottom));
            cursor = bottom + spacing;
        }
        let raw_total_h = (cursor - spacing + pad).max(1.0);
        (raw_bounds, raw_total_h)
    }

    /// Computes the clamped scale factor mapping estimated `raw_total_h` to measured
    /// `content_height` (falling back to `1.0` when unmeasured).
    #[inline]
    pub fn raw_bounds_scale(&self, raw_total_h: f32) -> f32 {
        if self.content_height.is_finite()
            && self.content_height > 1.0
            && raw_total_h.is_finite()
            && raw_total_h > 0.0
        {
            (self.content_height / raw_total_h).clamp(0.2, 5.0)
        } else {
            1.0
        }
    }

    /// Symmetrically clamps `focused_idx` inside `[scroll_y, scroll_y + viewport_height]` using
    /// `heights` (with `card_spacing` and `vertical_padding`), clearing `sub_focus` whenever
    /// `focused_idx` moves to a visible card.
    pub fn clamp_focus_to_viewport(
        &mut self,
        heights: &[f32],
        card_spacing: f32,
        vertical_padding: f32,
    ) -> bool {
        if heights.is_empty() {
            self.viewport_index_band = None;
            return false;
        }
        let (raw_bounds, raw_total_h) = Self::build_raw_bounds(heights, card_spacing, vertical_padding);
        self.clamp_focus_to_viewport_bounds(&raw_bounds, raw_total_h)
    }

    /// Computes the normalized item-index-space viewport band `(start_ratio, end_ratio)` in
    /// `0.0..=1.0` from explicit `(item_idx, top_px, bottom_px)` card bounds and `raw_total_h`,
    /// storing it as a self-validating [`ViewportIndexBand`] in `self.viewport_index_band`.
    ///
    /// Because minimap ticks and the focused-post bar are plotted in item-index space
    /// (`[i / N, (i + 1) / N]`), mapping `[scroll_y, scroll_y + viewport_height]` through
    /// per-card bounds keeps the minimap viewport rectangle aligned with the actual visible posts
    /// even when tall measured cards (e.g. OP or expanded images) sit above shorter unmeasured
    /// cards.
    pub fn update_viewport_index_ratios_from_bounds(
        &mut self,
        raw_bounds: &[(usize, f32, f32)],
        raw_total_h: f32,
    ) {
        let n = raw_bounds.len();
        if n == 0 || !raw_total_h.is_finite() || raw_total_h <= 1.0 {
            self.viewport_index_band = None;
            return;
        }
        let scale = self.raw_bounds_scale(raw_total_h);
        let total_h = (raw_total_h * scale).max(1.0);
        let vp_h = if self.viewport_height.is_finite() && self.viewport_height > 0.0 {
            self.viewport_height
        } else {
            700.0
        };
        let max_scroll = (total_h - vp_h).max(0.0);
        let vp_top = if self.scroll_y.is_finite() {
            self.scroll_y.clamp(0.0, max_scroll)
        } else {
            0.0
        };
        let vp_bottom = (vp_top + vp_h).min(total_h);

        let y_to_ratio = |y: f32| -> f32 {
            let first_top = raw_bounds[0].1 * scale;
            if y <= first_top {
                return 0.0;
            }
            let last_bottom = raw_bounds[n - 1].2 * scale;
            if y >= last_bottom {
                return 1.0;
            }
            let pos = raw_bounds.partition_point(|&(_, _, b)| b * scale <= y);
            if pos >= n {
                return 1.0;
            }
            let top = raw_bounds[pos].1 * scale;
            let bottom = raw_bounds[pos].2 * scale;
            let frac = if y <= top {
                0.0
            } else {
                ((y - top) / (bottom - top).max(1.0)).clamp(0.0, 1.0)
            };
            ((pos as f32 + frac) / n as f32).clamp(0.0, 1.0)
        };

        let start = y_to_ratio(vp_top);
        let end = y_to_ratio(vp_bottom).clamp(start, 1.0);
        self.viewport_index_band = Some(ViewportIndexBand {
            start_ratio: start,
            end_ratio: end,
            for_scroll_y: self.scroll_y,
            for_viewport_h: self.viewport_height,
            for_content_h: self.content_height,
        });
    }

    /// Symmetrically clamps `focused_idx` inside `[scroll_y, scroll_y + viewport_height]` over
    /// explicit `(item_idx, top_px, bottom_px)` card bounds (supporting both dense `0..len` streams
    /// and filtered sparse index sets), clearing `sub_focus` whenever `focused_idx` moves.
    pub fn clamp_focus_to_viewport_bounds(
        &mut self,
        raw_bounds: &[(usize, f32, f32)],
        raw_total_h: f32,
    ) -> bool {
        if raw_bounds.is_empty() {
            self.viewport_index_band = None;
            return false;
        }
        let raw_total_h = raw_total_h.max(1.0);

        if (self.content_height - 1000.0).abs() < 1.0 && raw_total_h > 0.0 {
            self.content_height = raw_total_h;
        }
        self.update_viewport_index_ratios_from_bounds(raw_bounds, raw_total_h);

        let scale = self.raw_bounds_scale(raw_total_h);

        let scaled_bounds: Vec<(usize, f32, f32)> = raw_bounds
            .iter()
            .map(|&(idx, top, bottom)| (idx, top * scale, bottom * scale))
            .collect();

        let vp_top = self.scroll_y.max(0.0);
        let vp_h = self.viewport_height.max(200.0);
        let vp_bottom = vp_top + vp_h;
        let vp_center = 0.5 * (vp_top + vp_bottom);

        let is_substantially_visible = |top: f32, bottom: f32| -> bool {
            let card_h = (bottom - top).max(1.0);
            let overlap = (bottom.min(vp_bottom) - top.max(vp_top)).max(0.0);
            let min_overlap = (card_h.min(vp_h * 0.5) * 0.5).max(16.0).min(card_h);
            overlap >= min_overlap
        };

        let current_entry = scaled_bounds
            .iter()
            .copied()
            .find(|&(idx, _, _)| idx == self.focused_idx);
        let scrolled_down = if let Some((_, cur_top, cur_bottom)) = current_entry {
            if is_substantially_visible(cur_top, cur_bottom) {
                return false;
            }
            let cur_center = 0.5 * (cur_top + cur_bottom);
            cur_center < vp_center
        } else {
            true
        };

        let target_idx = if scrolled_down {
            scaled_bounds
                .iter()
                .find(|&&(_, top, bottom)| is_substantially_visible(top, bottom))
                .or_else(|| {
                    scaled_bounds
                        .iter()
                        .filter(|&&(_, top, bottom)| bottom > vp_top && top < vp_bottom)
                        .max_by(|a, b| {
                            let ov_a = (a.2.min(vp_bottom) - a.1.max(vp_top)).max(0.0);
                            let ov_b = (b.2.min(vp_bottom) - b.1.max(vp_top)).max(0.0);
                            ov_a.partial_cmp(&ov_b).unwrap_or(std::cmp::Ordering::Equal)
                        })
                })
                .or_else(|| {
                    if scaled_bounds.first().is_some_and(|first| vp_top <= first.1) {
                        scaled_bounds.first()
                    } else {
                        scaled_bounds.last()
                    }
                })
                .map(|&(idx, _, _)| idx)
        } else {
            scaled_bounds
                .iter()
                .rfind(|&&(_, top, bottom)| is_substantially_visible(top, bottom))
                .or_else(|| {
                    scaled_bounds
                        .iter()
                        .rev()
                        .filter(|&&(_, top, bottom)| bottom > vp_top && top < vp_bottom)
                        .max_by(|a, b| {
                            let ov_a = (a.2.min(vp_bottom) - a.1.max(vp_top)).max(0.0);
                            let ov_b = (b.2.min(vp_bottom) - b.1.max(vp_top)).max(0.0);
                            ov_a.partial_cmp(&ov_b).unwrap_or(std::cmp::Ordering::Equal)
                        })
                })
                .or_else(|| {
                    if scaled_bounds.last().is_some_and(|last| vp_bottom >= last.2) {
                        scaled_bounds.last()
                    } else {
                        scaled_bounds.first()
                    }
                })
                .map(|&(idx, _, _)| idx)
        };

        if let Some(new_idx) = target_idx
            && new_idx != self.focused_idx
        {
            self.focused_idx = new_idx;
            self.sub_focus = None;
            true
        } else {
            false
        }
    }

    fn update_viewport_index_band_from_heights(
        &mut self,
        est_heights: &[f32],
        card_spacing: f32,
        vertical_padding: f32,
    ) {
        if est_heights.is_empty() {
            self.viewport_index_band = None;
            return;
        }
        let (raw_bounds, raw_total_h) =
            Self::build_raw_bounds(est_heights, card_spacing, vertical_padding);
        self.update_viewport_index_ratios_from_bounds(&raw_bounds, raw_total_h);
    }

    /// Processes a viewport scroll event, applying deadband filtering, Phase-2 realignment extraction,
    /// and symmetrical viewport focus clamping on unsuppressed user scrolls.
    pub fn on_scrolled(
        &mut self,
        metrics: ScrollViewportMetrics,
        est_heights: &[f32],
        card_spacing: f32,
        vertical_padding: f32,
    ) -> ScrollUpdateOutcome<SubKey> {
        if self.is_within_scroll_deadband(
            metrics.scroll_y,
            metrics.viewport_width,
            metrics.viewport_height,
            metrics.content_height,
        ) {
            self.suppress_next_scroll_focus_clamp = false;
            if self.effective_viewport_index_ratios().is_none() && !est_heights.is_empty() {
                self.update_viewport_index_band_from_heights(
                    est_heights,
                    card_spacing,
                    vertical_padding,
                );
            }
            return ScrollUpdateOutcome {
                accepted: false,
                focus_clamped: false,
                realign_target: None,
            };
        }

        let y_changed = (self.scroll_y - metrics.scroll_y).abs() >= 0.5;
        let suppress_clamp = std::mem::take(&mut self.suppress_next_scroll_focus_clamp);
        self.scroll_y = metrics.scroll_y;
        self.viewport_y = metrics.viewport_y;
        self.viewport_width = metrics.viewport_width;
        self.viewport_height = metrics.viewport_height;
        self.content_height = metrics.content_height;

        let realign_target = self.pending_scroll_realign.take();
        let focus_clamped = if !suppress_clamp && y_changed && realign_target.is_none() {
            self.clamp_focus_to_viewport(est_heights, card_spacing, vertical_padding)
        } else {
            self.update_viewport_index_band_from_heights(
                est_heights,
                card_spacing,
                vertical_padding,
            );
            false
        };

        ScrollUpdateOutcome {
            accepted: true,
            focus_clamped,
            realign_target,
        }
    }
}

/// Computes the two-slice virtualized window plan for a vertical card stream using default
/// [`VIRTUAL_STREAM_CARD_SPACING`] (`12.0`px).
///
/// Streams with `<= 80` visible items are returned unvirtualized (`0..n` with zero spacers).
/// Streams above `80` items quantize ranges to `16`-item chunks, mounting the active viewport
/// slice (plus overscan) and an optional focused-item slice when focus lies outside the viewport.
pub fn compute_virtual_stream_plan(
    est_heights: &[f32],
    scroll_y: f32,
    viewport_height: f32,
    focused_vis_idx: Option<usize>,
) -> VirtualStreamPlan {
    compute_virtual_stream_plan_with_spacing(
        est_heights,
        scroll_y,
        viewport_height,
        focused_vis_idx,
        VIRTUAL_STREAM_CARD_SPACING,
    )
}

/// Tuning parameters for [`compute_virtual_stream_plan_with_params`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VirtualStreamPlanParams {
    pub card_spacing: f32,
    pub threshold: usize,
    pub overscan_px: f32,
    pub min_viewport_height: f32,
    pub min_mounted_items: usize,
    pub chunk_size: usize,
}

impl Default for VirtualStreamPlanParams {
    fn default() -> Self {
        Self {
            card_spacing: VIRTUAL_STREAM_CARD_SPACING,
            threshold: VIRTUAL_STREAM_THRESHOLD,
            overscan_px: 900.0,
            min_viewport_height: 600.0,
            min_mounted_items: 32,
            chunk_size: VIRTUAL_STREAM_CHUNK_SIZE,
        }
    }
}

/// Computes the two-slice virtualized window plan with a caller-specified `card_spacing`.
pub fn compute_virtual_stream_plan_with_spacing(
    est_heights: &[f32],
    scroll_y: f32,
    viewport_height: f32,
    focused_vis_idx: Option<usize>,
    card_spacing: f32,
) -> VirtualStreamPlan {
    compute_virtual_stream_plan_with_params(
        est_heights,
        scroll_y,
        viewport_height,
        focused_vis_idx,
        VirtualStreamPlanParams {
            card_spacing,
            ..VirtualStreamPlanParams::default()
        },
    )
}

/// Computes the two-slice virtualized window plan with explicit [`VirtualStreamPlanParams`].
pub fn compute_virtual_stream_plan_with_params(
    est_heights: &[f32],
    scroll_y: f32,
    viewport_height: f32,
    focused_vis_idx: Option<usize>,
    params: VirtualStreamPlanParams,
) -> VirtualStreamPlan {
    let n = est_heights.len();
    if n <= params.threshold {
        return VirtualStreamPlan {
            top_spacer_px: 0.0,
            first_range: 0..n,
            middle_spacer_px: 0.0,
            second_range: None,
            bottom_spacer_px: 0.0,
        };
    }

    let spacing = params.card_spacing.max(0.0);
    let chunk = params.chunk_size.max(1);
    let min_mounted = params.min_mounted_items.max(1);
    let mut cum_y = Vec::with_capacity(n + 1);
    let mut acc = 0.0f32;
    cum_y.push(0.0);
    for &h in est_heights {
        acc += h.max(24.0) + spacing;
        cum_y.push(acc);
    }

    let vp_h = viewport_height.max(params.min_viewport_height.max(1.0));
    let total_est_h = cum_y.last().copied().unwrap_or(0.0);
    let max_est_scroll = (total_est_h - vp_h).max(0.0);
    let clamped_scroll = scroll_y.clamp(0.0, max_est_scroll);
    let overscan = params.overscan_px.max(0.0);

    let raw_s_start = cum_y
        .partition_point(|&y| y < (clamped_scroll - overscan).max(0.0))
        .saturating_sub(1)
        .min(n - 1);
    let raw_s_end = cum_y
        .partition_point(|&y| y <= clamped_scroll + vp_h + overscan)
        .clamp(raw_s_start.saturating_add(min_mounted).min(n), n);
    let s_start = (raw_s_start / chunk) * chunk;
    let s_end = (raw_s_end.div_ceil(chunk).saturating_mul(chunk)).min(n);

    let scroll_center_idx = cum_y
        .partition_point(|&y| y < clamped_scroll)
        .saturating_sub(1)
        .min(n - 1);
    let f_idx = focused_vis_idx.unwrap_or(scroll_center_idx).min(n - 1);
    let f_chunk = (f_idx / chunk) * chunk;
    let half_window = min_mounted / 2;
    let f_start = f_chunk.saturating_sub(half_window);
    let f_end = f_chunk
        .saturating_add(min_mounted.saturating_add(half_window))
        .min(n);

    let spacer_px = |a: usize, b: usize| -> f32 {
        if b > a {
            ((cum_y[b] - cum_y[a]) - spacing).max(0.0)
        } else {
            0.0
        }
    };

    if f_start <= s_end.saturating_add(chunk) && s_start <= f_end.saturating_add(chunk) {
        let u_start = s_start.min(f_start);
        let u_end = s_end.max(f_end).min(n);
        VirtualStreamPlan {
            top_spacer_px: spacer_px(0, u_start),
            first_range: u_start..u_end,
            middle_spacer_px: 0.0,
            second_range: None,
            bottom_spacer_px: spacer_px(u_end, n),
        }
    } else {
        let (r1, r2) = if s_start < f_start {
            (s_start..s_end, f_start..f_end)
        } else {
            (f_start..f_end, s_start..s_end)
        };
        VirtualStreamPlan {
            top_spacer_px: spacer_px(0, r1.start),
            first_range: r1.clone(),
            middle_spacer_px: spacer_px(r1.end, r2.start),
            second_range: Some(r2.clone()),
            bottom_spacer_px: spacer_px(r2.end, n),
        }
    }
}

/// Default vertical viewport overscan (`300.0`px) when windowing 2D uniform-column grid rows.
pub const DEFAULT_GRID_OVERSCAN_PX: f32 = 300.0;

/// Computes the responsive column count (`>= 1`) for a uniform-width 2D card grid inside
/// `avail_inner_width` with `card_outer_width` and horizontal gap `h_gap`.
pub fn compute_uniform_grid_columns(
    avail_inner_width: f32,
    card_outer_width: f32,
    h_gap: f32,
) -> usize {
    let cw = card_outer_width.max(1.0);
    let gap = h_gap.max(0.0);
    ((avail_inner_width.max(cw) + gap) / (cw + gap))
        .floor()
        .max(1.0) as usize
}

/// Precomputed row prefix-sum offsets and heights for a 2D uniform-column grid (`Gallery`, `Catalog`),
/// supporting $O(\log R)$ binary-searched viewport row windowing and $O(1)$ unmounted item rect synthesis.
#[derive(Debug, Clone, PartialEq)]
pub struct UniformGridLayout {
    pub cols: usize,
    pub item_count: usize,
    pub card_outer_width: f32,
    pub h_gap: f32,
    pub v_gap: f32,
    pub row_y: Vec<f32>,
    pub row_h: Vec<f32>,
    pub total_height: f32,
}

impl UniformGridLayout {
    /// Builds a [`UniformGridLayout`] over `0..item_count`, computing `cols` from
    /// `(avail_inner_width, card_outer_width, h_gap)` and setting each row's height to the maximum
    /// height of the items in that row.
    pub fn from_item_heights(
        item_count: usize,
        avail_inner_width: f32,
        card_outer_width: f32,
        h_gap: f32,
        v_gap: f32,
        mut item_height: impl FnMut(usize) -> f32,
    ) -> Self {
        let cw = card_outer_width.max(1.0);
        let hg = h_gap.max(0.0);
        let vg = v_gap.max(0.0);
        let cols = compute_uniform_grid_columns(avail_inner_width, cw, hg);
        if item_count == 0 {
            return Self {
                cols,
                item_count: 0,
                card_outer_width: cw,
                h_gap: hg,
                v_gap: vg,
                row_y: Vec::new(),
                row_h: Vec::new(),
                total_height: 0.0,
            };
        }

        let row_count = item_count.div_ceil(cols);
        let mut row_y = Vec::with_capacity(row_count);
        let mut row_h = Vec::with_capacity(row_count);
        let mut acc_y = 0.0_f32;
        for r in 0..row_count {
            let start = r * cols;
            let end = (start + cols).min(item_count);
            let rh = (start..end)
                .map(&mut item_height)
                .fold(0.0_f32, f32::max);
            row_y.push(acc_y);
            row_h.push(rh);
            acc_y += rh + vg;
        }
        let total_height = (acc_y - vg).max(0.0);
        Self {
            cols,
            item_count,
            card_outer_width: cw,
            h_gap: hg,
            v_gap: vg,
            row_y,
            row_h,
            total_height,
        }
    }

    pub fn row_count(&self) -> usize {
        self.row_h.len()
    }

    pub fn row_item_range(&self, row_idx: usize) -> Range<usize> {
        let start = (row_idx * self.cols).min(self.item_count);
        let end = (start + self.cols).min(self.item_count);
        start..end
    }

    /// Binary-searches `row_y` in $O(\log R)$ to return the visible `[start_row..end_row)` slice
    /// intersecting `[vis_top - overscan_px, vis_bottom + overscan_px]`.
    pub fn visible_row_range(&self, vis_top: f32, vis_bottom: f32, overscan_px: f32) -> Range<usize> {
        let row_count = self.row_h.len();
        if row_count == 0 {
            return 0..0;
        }
        let ov = overscan_px.max(0.0);
        let mount_top = (vis_top.max(0.0) - ov).max(0.0);
        let mount_bottom = vis_bottom.max(vis_top + 1.0) + ov;

        let mut start_row = self
            .row_y
            .partition_point(|&y| y <= mount_top)
            .saturating_sub(1)
            .min(row_count - 1);
        while start_row + 1 < row_count
            && self.row_y[start_row] + self.row_h[start_row] <= mount_top
        {
            start_row += 1;
        }
        let end_row = self
            .row_y
            .partition_point(|&y| y <= mount_bottom)
            .max(start_row + 1)
            .min(row_count);
        start_row..end_row
    }

    /// Returns the grid-local `(x_rel, y_rel)` top-left offset of item `flat_idx`.
    pub fn item_rel_origin(&self, flat_idx: usize) -> (f32, f32) {
        if self.cols == 0 || self.row_y.is_empty() {
            return (0.0, 0.0);
        }
        let r = (flat_idx / self.cols).min(self.row_y.len() - 1);
        let c = flat_idx % self.cols;
        (
            (c as f32) * (self.card_outer_width + self.h_gap),
            self.row_y[r],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stream_command_action_name_round_trip_all_15_variants() {
        assert_eq!(StreamCommand::ALL.len(), 15);
        for cmd in StreamCommand::ALL {
            let name = cmd.action_name();
            assert_eq!(
                StreamCommand::from_action_name(name),
                Some(cmd),
                "round-trip failed for {cmd:?} ({name})"
            );
        }
        assert_eq!(StreamCommand::from_action_name("unknown_stream_action"), None);
        assert_eq!(StreamCommand::from_action_name(""), None);
    }

    #[test]
    fn test_execute_command_next_prev_top_bottom_and_empty_stream() {
        let mut empty = VirtualStream::<()>::new();
        let empty_res = empty.execute_command(StreamCommand::Next, &[], 80.0);
        assert!(empty_res.handled);
        assert_eq!(empty_res.scroll_target, None);
        assert!(!empty_res.focus_changed);

        let keys = [100_u64, 200, 300, 400];
        let mut stream = VirtualStream::<()>::new();
        assert_eq!(stream.focused_idx, 0);

        // Next steps forward
        let r1 = stream.execute_command(StreamCommand::Next, &keys, 80.0);
        assert!(r1.handled);
        assert!(r1.focus_changed);
        assert_eq!(stream.focused_idx, 1);
        assert_eq!(
            r1.scroll_target,
            Some(StreamScrollTarget::FocusStep {
                index: 1,
                sub_key: None,
                is_down: true,
            })
        );

        // Prev steps backward
        let r2 = stream.execute_command(StreamCommand::Prev, &keys, 80.0);
        assert!(r2.handled);
        assert!(r2.focus_changed);
        assert_eq!(stream.focused_idx, 0);
        assert_eq!(
            r2.scroll_target,
            Some(StreamScrollTarget::FocusStep {
                index: 0,
                sub_key: None,
                is_down: false,
            })
        );

        // Prev at index 0 snaps to start without changing focus
        let r3 = stream.execute_command(StreamCommand::Prev, &keys, 80.0);
        assert!(r3.handled);
        assert!(!r3.focus_changed);
        assert_eq!(r3.scroll_target, Some(StreamScrollTarget::SnapStart));

        // Bottom records jump origin and snaps to end
        stream.scroll_y = 140.0;
        let r4 = stream.execute_command(StreamCommand::Bottom, &keys, 80.0);
        assert!(r4.handled);
        assert!(r4.focus_changed);
        assert_eq!(stream.focused_idx, 3);
        assert_eq!(r4.scroll_target, Some(StreamScrollTarget::SnapEnd));
        assert_eq!(stream.jump_list.len(), 1);
        assert_eq!(stream.jump_list.entries()[0].item_key, 100);
        assert!((stream.jump_list.entries()[0].scroll_y - 140.0).abs() < f32::EPSILON);

        // Next at last item snaps to end without changing focus
        let r5 = stream.execute_command(StreamCommand::Next, &keys, 80.0);
        assert!(r5.handled);
        assert!(!r5.focus_changed);
        assert_eq!(r5.scroll_target, Some(StreamScrollTarget::SnapEnd));

        // Top records jump origin and snaps to start
        stream.scroll_y = 820.0;
        let r6 = stream.execute_command(StreamCommand::Top, &keys, 80.0);
        assert!(r6.handled);
        assert!(r6.focus_changed);
        assert_eq!(stream.focused_idx, 0);
        assert_eq!(r6.scroll_target, Some(StreamScrollTarget::SnapStart));
        assert_eq!(stream.scroll_y, 0.0);
        assert_eq!(stream.jump_list.len(), 2);
        assert_eq!(stream.jump_list.entries()[1].item_key, 400);
        assert!((stream.jump_list.entries()[1].scroll_y - 820.0).abs() < f32::EPSILON);
    }

    #[test]
    fn test_execute_command_jump_back_and_forward_restores_scroll_y_and_sub_key() {
        let keys = [10_u64, 20, 30];
        let mut stream = VirtualStream::<NestedPath>::new();
        stream.focused_idx = 1;
        stream.sub_focus = Some(vec![20, 99]);
        stream.scroll_y = 312.5;

        // Top from nested sub-focus records (20, Some([20, 99]), 312.5)
        let top_res = stream.execute_command(StreamCommand::Top, &keys, 80.0);
        assert!(top_res.focus_changed);
        assert_eq!(stream.focused_idx, 0);
        assert_eq!(stream.sub_focus, None);
        assert_eq!(stream.scroll_y, 0.0);

        // Move slightly before jumping back
        stream.scroll_y = 45.0;
        let back_res = stream.execute_command(StreamCommand::JumpBack, &keys, 80.0);
        assert!(back_res.handled);
        assert!(back_res.jump_restored);
        assert!(back_res.focus_changed);
        assert_eq!(stream.focused_idx, 1);
        assert_eq!(stream.sub_focus, Some(vec![20, 99]));
        assert!((stream.scroll_y - 312.5).abs() < f32::EPSILON);
        assert_eq!(back_res.scroll_to_y, Some(312.5));
        assert!(stream.suppress_next_scroll_focus_clamp);

        // JumpForward restores the saved live tip (item 10, None, 45.0)
        let fwd_res = stream.execute_command(StreamCommand::JumpForward, &keys, 80.0);
        assert!(fwd_res.handled);
        assert!(fwd_res.jump_restored);
        assert!(fwd_res.focus_changed);
        assert_eq!(stream.focused_idx, 0);
        assert_eq!(stream.sub_focus, None);
        assert!((stream.scroll_y - 45.0).abs() < f32::EPSILON);
        assert_eq!(fwd_res.scroll_to_y, Some(45.0));

        // JumpForward past end is a clean no-op
        let end_res = stream.execute_command(StreamCommand::JumpForward, &keys, 80.0);
        assert!(end_res.handled);
        assert!(!end_res.jump_restored);
        assert_eq!(end_res.scroll_to_y, None);
    }

    #[test]
    fn test_execute_command_align_top_bottom_and_scroll_page_deltas() {
        let keys = [1_u64, 2, 3];
        let mut stream = VirtualStream::<u8>::new();
        stream.focused_idx = 2;
        stream.sub_focus = Some(1);
        stream.viewport_height = 600.0;
        stream.scroll_y = 200.0;

        let align_top = stream.execute_command(StreamCommand::AlignTop, &keys, 80.0);
        assert!(align_top.handled);
        assert_eq!(
            align_top.scroll_target,
            Some(StreamScrollTarget::AlignEdge {
                index: 2,
                sub_key: Some(1),
                align_top: true,
            })
        );

        let align_bottom = stream.execute_command(StreamCommand::AlignBottom, &keys, 80.0);
        assert!(align_bottom.handled);
        assert_eq!(
            align_bottom.scroll_target,
            Some(StreamScrollTarget::AlignEdge {
                index: 2,
                sub_key: Some(1),
                align_top: false,
            })
        );

        let down = stream.execute_command(StreamCommand::ScrollDown, &keys, 75.0);
        assert_eq!(down.scroll_delta, Some(75.0));
        assert!((stream.scroll_y - 275.0).abs() < f32::EPSILON);

        let up = stream.execute_command(StreamCommand::ScrollUp, &keys, 75.0);
        assert_eq!(up.scroll_delta, Some(-75.0));
        assert!((stream.scroll_y - 200.0).abs() < f32::EPSILON);

        let expected_page = stream_page_scroll_delta(600.0);
        let pg_down = stream.execute_command(StreamCommand::PageDown, &keys, 80.0);
        assert_eq!(pg_down.scroll_delta, Some(expected_page));
        assert!((stream.scroll_y - (200.0 + expected_page)).abs() < f32::EPSILON);

        let pg_up = stream.execute_command(StreamCommand::PageUp, &keys, 80.0);
        assert_eq!(pg_up.scroll_delta, Some(-expected_page));
        assert!((stream.scroll_y - 200.0).abs() < f32::EPSILON);

        // Scrolling above 0.0 clamps scroll_y at 0.0
        let clamp_up = stream.execute_command(StreamCommand::PageUp, &keys, 80.0);
        assert_eq!(clamp_up.scroll_delta, Some(-expected_page));
        assert_eq!(stream.scroll_y, 0.0);
    }

    #[test]
    fn test_execute_command_selection_lifecycle() {
        let keys = [50_u64, 60, 70];
        let mut stream = VirtualStream::<()>::new();
        stream.focused_idx = 1;

        // ToggleSelectedOnly is a no-op when no items are selected
        let noop_filter = stream.execute_command(StreamCommand::ToggleSelectedOnly, &keys, 80.0);
        assert!(noop_filter.handled);
        assert!(!noop_filter.selection_changed);
        assert!(!stream.is_selected_only());

        // ToggleSelection marks focused key (60)
        let sel = stream.execute_command(StreamCommand::ToggleSelection, &keys, 80.0);
        assert!(sel.handled);
        assert!(sel.selection_changed);
        assert!(stream.is_card_selected(60));
        assert_eq!(stream.selected_count(), 1);

        // ToggleSelectedOnly now enables filter
        let on_filter = stream.execute_command(StreamCommand::ToggleSelectedOnly, &keys, 80.0);
        assert!(on_filter.handled);
        assert!(on_filter.selection_changed);
        assert!(stream.is_selected_only());

        // ClearSelection resets both selected_keys and selected_only
        let cleared = stream.execute_command(StreamCommand::ClearSelection, &keys, 80.0);
        assert!(cleared.handled);
        assert!(cleared.selection_changed);
        assert_eq!(stream.selected_count(), 0);
        assert!(!stream.is_selected_only());

        // Second ClearSelection reports selection_changed = false
        let cleared_again = stream.execute_command(StreamCommand::ClearSelection, &keys, 80.0);
        assert!(cleared_again.handled);
        assert!(!cleared_again.selection_changed);
    }

    #[test]
    fn test_inline_reply_tree_step_parent_first_child_and_sibling() {
        let mut tree = InlineReplyTree::new();

        // h at root (None) is a safe no-op
        assert_eq!(tree.step_parent(None), None);
        assert_eq!(tree.step_parent(Some(&[100])), None);

        // l at root auto-expands direct replies [201, 202, 203] and focuses first child
        let (first, did_expand) = tree
            .step_first_child(100, None, |parent| {
                assert_eq!(parent, &[100]);
                vec![203, 201, 202]
            })
            .expect("l should auto-expand and focus first child");
        assert!(did_expand);
        assert_eq!(first, vec![100, 201]);

        // Repeating l from root when already expanded reuses existing children without re-expanding
        let (first_again, did_expand_again) = tree
            .step_first_child(100, None, |_| panic!("should not invoke targets_fn when already expanded"))
            .expect("l should focus already-expanded first child");
        assert!(!did_expand_again);
        assert_eq!(first_again, vec![100, 201]);

        // j/k sibling stepping clamps at boundaries
        assert_eq!(tree.step_sibling(&[100, 201], false), None);
        assert_eq!(tree.step_sibling(&[100, 201], true), Some(vec![100, 202]));
        assert_eq!(tree.step_sibling(&[100, 202], true), Some(vec![100, 203]));
        assert_eq!(tree.step_sibling(&[100, 203], true), None);
        assert_eq!(tree.step_sibling(&[100, 203], false), Some(vec![100, 202]));

        // l from depth 1 [100, 202] auto-expands depth 2 children [301, 302]
        let (grandchild, did_expand_gc) = tree
            .step_first_child(100, Some(&[100, 202]), |parent| {
                assert_eq!(parent, &[100, 202]);
                vec![301, 302]
            })
            .expect("l should auto-expand depth 2");
        assert!(did_expand_gc);
        assert_eq!(grandchild, vec![100, 202, 301]);

        // j/k at depth 2 steps between [301, 302] and clamps
        assert_eq!(tree.step_sibling(&[100, 202, 301], false), None);
        assert_eq!(tree.step_sibling(&[100, 202, 301], true), Some(vec![100, 202, 302]));
        assert_eq!(tree.step_sibling(&[100, 202, 302], true), None);

        // h from depth 2 -> depth 1 -> root -> no-op
        assert_eq!(tree.step_parent(Some(&[100, 202, 302])), Some(Some(vec![100, 202])));
        assert_eq!(tree.step_parent(Some(&[100, 202])), Some(None));
        assert_eq!(tree.step_parent(None), None);

        // l on a leaf with no replies returns None
        assert_eq!(tree.step_first_child(100, Some(&[100, 202, 302]), |_| Vec::new()), None);
    }

    #[test]
    fn test_nested_stream_command_action_name_roundtrip() {
        for cmd in StreamCommand::ALL {
            let wrapped = NestedStreamCommand::Stream(cmd);
            let name = wrapped.action_name();
            assert_eq!(NestedStreamCommand::from_action_name(name), Some(wrapped));
        }
        for nested in [
            NestedStreamCommand::NestParent,
            NestedStreamCommand::NestChild,
            NestedStreamCommand::NextNested,
            NestedStreamCommand::PrevNested,
            NestedStreamCommand::JumpToNestedPost,
        ] {
            let name = nested.action_name();
            assert_eq!(NestedStreamCommand::from_action_name(name), Some(nested));
        }
        assert_eq!(NestedStreamCommand::from_action_name("not_a_cmd"), None);
    }

    #[test]
    fn test_execute_inline_nested_command_full_lifecycle() {
        let keys = [100u64, 201, 202, 301];
        let adapter = InlineNestedPathAdapter::with_lazy_targets(|_root_idx, parent| match parent {
            [100] => vec![201, 202],
            [100, 201] => vec![301, 999], // 301 is local, 999 is non-local
            _ => Vec::new(),
        });

        let mut stream = VirtualStream::<NestedPath>::new();
        stream.scroll_y = 240.0;

        // Empty stream returns clean no-op
        let mut empty = VirtualStream::<NestedPath>::new();
        assert!(!empty
            .execute_inline_nested_command(NestedStreamCommand::NestChild, &[], &adapter, 80.0)
            .handled);
        assert!(!empty
            .execute_inline_nested_command(NestedStreamCommand::NextNested, &[], &adapter, 80.0)
            .handled);
        assert!(!empty
            .execute_inline_nested_command(
                NestedStreamCommand::JumpToNestedPost,
                &[],
                &adapter,
                80.0
            )
            .handled);

        // h at root is unhandled no-op
        let h_root = stream.execute_inline_nested_command(
            NestedStreamCommand::NestParent,
            &keys,
            &adapter,
            80.0,
        );
        assert!(!h_root.handled);
        assert!(!h_root.changed);

        // l at root lazily expands [201, 202] and focuses [100, 201]
        let l1 = stream.execute_inline_nested_command(
            NestedStreamCommand::NestChild,
            &keys,
            &adapter,
            80.0,
        );
        assert!(l1.handled && l1.changed && l1.expanded_children);
        assert_eq!(stream.sub_focus, Some(vec![100, 201]));
        assert_eq!(
            l1.scroll_target,
            Some(StreamScrollTarget::FocusBody {
                index: 0,
                sub_key: Some(vec![100, 201]),
                is_down: true,
            })
        );

        // j/k while nested steps siblings [100, 201] <-> [100, 202] and clamps at boundaries
        let k_clamp = stream.execute_inline_nested_command(
            NestedStreamCommand::Stream(StreamCommand::Prev),
            &keys,
            &adapter,
            80.0,
        );
        assert!(k_clamp.handled && !k_clamp.changed);
        assert_eq!(stream.sub_focus, Some(vec![100, 201]));

        let j_sib = stream.execute_inline_nested_command(
            NestedStreamCommand::Stream(StreamCommand::Next),
            &keys,
            &adapter,
            80.0,
        );
        assert!(j_sib.handled && j_sib.changed);
        assert_eq!(stream.sub_focus, Some(vec![100, 202]));

        let j_clamp = stream.execute_inline_nested_command(
            NestedStreamCommand::Stream(StreamCommand::Next),
            &keys,
            &adapter,
            80.0,
        );
        assert!(j_clamp.handled && !j_clamp.changed);
        assert_eq!(stream.focused_idx, 0);

        // Step back to [100, 201], expand depth-2 [301, 999] with l
        let _ = stream.execute_inline_nested_command(
            NestedStreamCommand::Stream(StreamCommand::Prev),
            &keys,
            &adapter,
            80.0,
        );
        let l2 = stream.execute_inline_nested_command(
            NestedStreamCommand::NestChild,
            &keys,
            &adapter,
            80.0,
        );
        assert!(l2.handled && l2.changed && l2.expanded_children);
        assert_eq!(stream.sub_focus, Some(vec![100, 201, 301]));

        // J/K pre-order DFS traversal: [100, 201, 301] -> [100, 201, 999] -> [100, 202] -> None (root)
        let dfs1 = stream.execute_inline_nested_command(
            NestedStreamCommand::NextNested,
            &keys,
            &adapter,
            80.0,
        );
        assert!(dfs1.handled && dfs1.changed);
        assert_eq!(stream.sub_focus, Some(vec![100, 201, 999]));

        // T on non-local target 999 returns handled=false with jump_target_not_local=Some(999)
        let t_nonlocal = stream.execute_inline_nested_command(
            NestedStreamCommand::JumpToNestedPost,
            &keys,
            &adapter,
            80.0,
        );
        assert!(!t_nonlocal.handled);
        assert_eq!(t_nonlocal.jump_target_not_local, Some(999));

        // K steps back to [100, 201, 301], then T jumps to local root idx 3 (key 301) and pushes jump_list
        let _ = stream.execute_inline_nested_command(
            NestedStreamCommand::PrevNested,
            &keys,
            &adapter,
            80.0,
        );
        assert_eq!(stream.sub_focus, Some(vec![100, 201, 301]));
        let t_local = stream.execute_inline_nested_command(
            NestedStreamCommand::JumpToNestedPost,
            &keys,
            &adapter,
            80.0,
        );
        assert!(t_local.handled && t_local.changed);
        assert_eq!(stream.focused_idx, 3);
        assert_eq!(stream.sub_focus, None);
        assert_eq!(
            t_local.scroll_target,
            Some(StreamScrollTarget::AlignEdge {
                index: 3,
                sub_key: None,
                align_top: true,
            })
        );

        // Ctrl+o (JumpBack) restores exact root idx 0, sub_focus [100, 201, 301], and scroll_y 240.0
        let back = stream.execute_inline_nested_command(
            NestedStreamCommand::Stream(StreamCommand::JumpBack),
            &keys,
            &adapter,
            80.0,
        );
        assert!(back.handled && back.jump_restored);
        assert_eq!(stream.focused_idx, 0);
        assert_eq!(stream.sub_focus, Some(vec![100, 201, 301]));
        assert_eq!(back.scroll_to_y, Some(240.0));

        // G (Bottom) clears stale nested focus and lands on last root item
        let bottom = stream.execute_inline_nested_command(
            NestedStreamCommand::Stream(StreamCommand::Bottom),
            &keys,
            &adapter,
            80.0,
        );
        assert!(bottom.handled && bottom.changed);
        assert_eq!(stream.focused_idx, 3);
        assert_eq!(stream.sub_focus, None);
        assert_eq!(bottom.scroll_target, Some(StreamScrollTarget::SnapEnd));

        // gg (Top) lands on item 0 and clears sub_focus
        let top = stream.execute_inline_nested_command(
            NestedStreamCommand::Stream(StreamCommand::Top),
            &keys,
            &adapter,
            80.0,
        );
        assert!(top.handled && top.changed);
        assert_eq!(stream.focused_idx, 0);
        assert_eq!(stream.sub_focus, None);
        assert_eq!(top.scroll_target, Some(StreamScrollTarget::SnapStart));

        // h from depth 2 -> depth 1 -> root
        stream.sub_focus = Some(vec![100, 201, 301]);
        let h1 = stream.execute_inline_nested_command(
            NestedStreamCommand::NestParent,
            &keys,
            &adapter,
            80.0,
        );
        assert!(h1.handled && h1.changed);
        assert_eq!(stream.sub_focus, Some(vec![100, 201]));
        let h2 = stream.execute_inline_nested_command(
            NestedStreamCommand::NestParent,
            &keys,
            &adapter,
            80.0,
        );
        assert!(h2.handled && h2.changed);
        assert_eq!(stream.sub_focus, None);
    }

    #[test]
    fn test_execute_flat_nested_command_tree_traversal_and_bottom_root() {
        // Tree layout:
        // 0: OP
        //   1: Top-level A
        //     2: Reply A.1
        //     3: Reply A.2
        //   4: Top-level B (collapsed/leaf)
        //     5: (hypothetically hidden if collapsed, here let's put 5 under B so last_top_level_idx == 4)
        struct MockFlatTree;
        impl FlatNestedTree for MockFlatTree {
            fn neighbors(&self, idx: usize) -> Option<FlatTreeNeighbors> {
                match idx {
                    0 => Some(FlatTreeNeighbors {
                        parent_idx: None,
                        first_child_idx: Some(1),
                        prev_sibling_idx: None,
                        next_sibling_idx: None,
                    }),
                    1 => Some(FlatTreeNeighbors {
                        parent_idx: Some(0),
                        first_child_idx: Some(2),
                        prev_sibling_idx: None,
                        next_sibling_idx: Some(4),
                    }),
                    2 => Some(FlatTreeNeighbors {
                        parent_idx: Some(1),
                        first_child_idx: None,
                        prev_sibling_idx: None,
                        next_sibling_idx: Some(3),
                    }),
                    3 => Some(FlatTreeNeighbors {
                        parent_idx: Some(1),
                        first_child_idx: None,
                        prev_sibling_idx: Some(2),
                        next_sibling_idx: None,
                    }),
                    4 => Some(FlatTreeNeighbors {
                        parent_idx: Some(0),
                        first_child_idx: Some(5),
                        prev_sibling_idx: Some(1),
                        next_sibling_idx: None,
                    }),
                    5 => Some(FlatTreeNeighbors {
                        parent_idx: Some(4),
                        first_child_idx: None,
                        prev_sibling_idx: None,
                        next_sibling_idx: None,
                    }),
                    _ => None,
                }
            }

            fn last_top_level_idx(&self) -> Option<usize> {
                Some(4)
            }
        }

        let keys = [0u64, 1, 2, 3, 4, 5];
        let tree = MockFlatTree;
        let mut stream = VirtualStream::<String>::new();
        stream.scroll_y = 120.0;

        // Empty stream no-op
        let mut empty = VirtualStream::<String>::new();
        assert!(!empty
            .execute_flat_nested_command(NestedStreamCommand::NestChild, &[], &tree, 80.0)
            .handled);

        // j from OP (0) enters first top-level comment (1); j again steps sibling to (4)
        let r1 = stream.execute_flat_nested_command(
            NestedStreamCommand::Stream(StreamCommand::Next),
            &keys,
            &tree,
            80.0,
        );
        assert!(r1.handled && r1.changed);
        assert_eq!(stream.focused_idx, 1);

        let r2 = stream.execute_flat_nested_command(
            NestedStreamCommand::Stream(StreamCommand::Next),
            &keys,
            &tree,
            80.0,
        );
        assert!(r2.handled && r2.changed);
        assert_eq!(stream.focused_idx, 4);

        // k from (4) -> (1) -> (0) OP
        let _ = stream.execute_flat_nested_command(
            NestedStreamCommand::Stream(StreamCommand::Prev),
            &keys,
            &tree,
            80.0,
        );
        assert_eq!(stream.focused_idx, 1);
        let _ = stream.execute_flat_nested_command(
            NestedStreamCommand::Stream(StreamCommand::Prev),
            &keys,
            &tree,
            80.0,
        );
        assert_eq!(stream.focused_idx, 0);

        // l dives 0 -> 1 -> 2; l on leaf (2) returns handled=false (caller can uncollapse/load-more)
        let _ = stream.execute_flat_nested_command(
            NestedStreamCommand::NestChild,
            &keys,
            &tree,
            80.0,
        );
        assert_eq!(stream.focused_idx, 1);
        let _ = stream.execute_flat_nested_command(
            NestedStreamCommand::NestChild,
            &keys,
            &tree,
            80.0,
        );
        assert_eq!(stream.focused_idx, 2);
        let l_leaf = stream.execute_flat_nested_command(
            NestedStreamCommand::NestChild,
            &keys,
            &tree,
            80.0,
        );
        assert!(!l_leaf.handled && !l_leaf.changed);

        // J/K full-tree visible DFS pre-order: 2 -> 3 -> 4
        let _ = stream.execute_flat_nested_command(
            NestedStreamCommand::NextNested,
            &keys,
            &tree,
            80.0,
        );
        assert_eq!(stream.focused_idx, 3);
        let _ = stream.execute_flat_nested_command(
            NestedStreamCommand::NextNested,
            &keys,
            &tree,
            80.0,
        );
        assert_eq!(stream.focused_idx, 4);
        let _ = stream.execute_flat_nested_command(
            NestedStreamCommand::PrevNested,
            &keys,
            &tree,
            80.0,
        );
        assert_eq!(stream.focused_idx, 3);

        // h climbs 3 -> 1 -> 0
        let _ = stream.execute_flat_nested_command(
            NestedStreamCommand::NestParent,
            &keys,
            &tree,
            80.0,
        );
        assert_eq!(stream.focused_idx, 1);

        // G lands on last top-level comment (4), NOT deepest leaf (5), and records jump in jump_list
        let bottom = stream.execute_flat_nested_command(
            NestedStreamCommand::Stream(StreamCommand::Bottom),
            &keys,
            &tree,
            80.0,
        );
        assert!(bottom.handled && bottom.changed);
        assert_eq!(stream.focused_idx, 4);

        // Ctrl+o restores prior focus (1) and scroll_y (120.0)
        let back = stream.execute_flat_nested_command(
            NestedStreamCommand::Stream(StreamCommand::JumpBack),
            &keys,
            &tree,
            80.0,
        );
        assert!(back.handled && back.jump_restored);
        assert_eq!(stream.focused_idx, 1);
        assert_eq!(back.scroll_to_y, Some(120.0));
    }

    #[test]
    fn test_execute_flat_nested_command_prev_returns_to_op_when_top_level_parent_is_none() {
        struct RedditStyleTree;
        impl FlatNestedTree for RedditStyleTree {
            fn neighbors(&self, idx: usize) -> Option<FlatTreeNeighbors> {
                match idx {
                    // OP (0) -> first top-level comment (1)
                    0 => Some(FlatTreeNeighbors {
                        parent_idx: None,
                        first_child_idx: Some(1),
                        prev_sibling_idx: None,
                        next_sibling_idx: None,
                    }),
                    // First top-level comment (1): parent_idx is None so `h` does not jump to OP
                    1 => Some(FlatTreeNeighbors {
                        parent_idx: None,
                        first_child_idx: Some(2),
                        prev_sibling_idx: None,
                        next_sibling_idx: Some(3),
                    }),
                    // First child reply (2) under comment (1)
                    2 => Some(FlatTreeNeighbors {
                        parent_idx: Some(1),
                        first_child_idx: None,
                        prev_sibling_idx: None,
                        next_sibling_idx: None,
                    }),
                    // Second top-level comment (3)
                    3 => Some(FlatTreeNeighbors {
                        parent_idx: None,
                        first_child_idx: None,
                        prev_sibling_idx: Some(1),
                        next_sibling_idx: None,
                    }),
                    _ => None,
                }
            }

            fn last_top_level_idx(&self) -> Option<usize> {
                Some(3)
            }
        }

        let keys = [0u64, 1, 2, 3];
        let mut stream = VirtualStream::<String>::new();
        assert_eq!(stream.focused_idx, 0);

        // j from OP -> first top-level comment (1)
        let down = stream.execute_flat_nested_command(
            NestedStreamCommand::Stream(StreamCommand::Next),
            &keys,
            &RedditStyleTree,
            80.0,
        );
        assert!(down.changed);
        assert_eq!(stream.focused_idx, 1);

        // h on top-level comment (1) must NOT jump to OP
        let left = stream.execute_flat_nested_command(
            NestedStreamCommand::NestParent,
            &keys,
            &RedditStyleTree,
            80.0,
        );
        assert!(!left.changed);
        assert_eq!(stream.focused_idx, 1);

        // k on first top-level comment (1) MUST return to OP (0)
        let up = stream.execute_flat_nested_command(
            NestedStreamCommand::Stream(StreamCommand::Prev),
            &keys,
            &RedditStyleTree,
            80.0,
        );
        assert!(up.changed, "k from first top-level comment must return to OP");
        assert_eq!(stream.focused_idx, 0);

        // j -> 1, l -> 2, then k on first child (2) must stay on (2) and NOT jump to OP
        let _ = stream.execute_flat_nested_command(
            NestedStreamCommand::Stream(StreamCommand::Next),
            &keys,
            &RedditStyleTree,
            80.0,
        );
        let _ = stream.execute_flat_nested_command(
            NestedStreamCommand::NestChild,
            &keys,
            &RedditStyleTree,
            80.0,
        );
        assert_eq!(stream.focused_idx, 2);
        let child_up = stream.execute_flat_nested_command(
            NestedStreamCommand::Stream(StreamCommand::Prev),
            &keys,
            &RedditStyleTree,
            80.0,
        );
        assert!(!child_up.changed);
        assert_eq!(stream.focused_idx, 2);

        // Count-prefixed NestChild on a leaf (2) must NOT report handled=true so plugin fallbacks run
        let leaf_l = stream.execute_flat_nested_command_with_count(
            NestedStreamCommand::NestChild,
            Some(2),
            &keys,
            &RedditStyleTree,
            80.0,
        );
        assert!(!leaf_l.handled && !leaf_l.changed);

        // Count-prefixed 2j from OP (0) -> 1 -> 3 (multi-step traversal across snapshot)
        stream.focused_idx = 0;
        let two_j = stream.execute_flat_nested_command_with_count(
            NestedStreamCommand::Stream(StreamCommand::Next),
            Some(2),
            &keys,
            &RedditStyleTree,
            80.0,
        );
        assert!(two_j.handled && two_j.changed);
        assert_eq!(stream.focused_idx, 3);
    }

    #[test]
    fn test_layout_geometry_hash_tracks_geometry_and_ignores_transient_focus_and_scroll() {
        let mut stream = VirtualStream::<NestedPath>::new();
        assert_eq!(stream.layout_geometry_hash(), 0);

        // Changing focused_idx, sub_focus, scroll/viewport metrics, or jump_list must NOT alter layout_geometry_hash
        stream.focused_idx = 42;
        stream.sub_focus = Some(vec![100, 200]);
        stream.scroll_y = 980.5;
        stream.viewport_y = 980.5;
        stream.viewport_width = 1280.0;
        stream.viewport_height = 720.0;
        stream.content_height = 9600.0;
        stream
            .jump_list
            .record_jump(StreamJumpEntry::root(100, 320.0));
        assert_eq!(
            stream.layout_geometry_hash(),
            0,
            "transient focus, sub_focus, scroll, viewport, and jump_list must not invalidate layout geometry"
        );

        // Toggling expanded_media changes layout_geometry_hash
        let k1 = StreamItemKey::root(100);
        stream.expanded_media.insert(k1.clone());
        let h_expanded = stream.layout_geometry_hash();
        assert_ne!(h_expanded, 0);

        // Moving sub_focus while expanded still keeps layout_geometry_hash identical
        stream.focused_idx = 7;
        stream.sub_focus = Some(vec![100, 300, 400]);
        assert_eq!(stream.layout_geometry_hash(), h_expanded);

        // Toggling zoomed_media, expanded_bodies, revealed_sensitive_media, filter stubs, reply_tree, and selection each change the hash
        stream.zoomed_media.insert(k1.clone());
        let h_zoomed = stream.layout_geometry_hash();
        assert_ne!(h_zoomed, h_expanded);

        stream.expanded_bodies.insert(k1.clone());
        let h_body = stream.layout_geometry_hash();
        assert_ne!(h_body, h_zoomed);

        stream.revealed_sensitive_media.insert(k1);
        let h_sens = stream.layout_geometry_hash();
        assert_ne!(h_sens, h_body);

        stream.expanded_filter_stubs.insert(55);
        let h_stub = stream.layout_geometry_hash();
        assert_ne!(h_stub, h_sens);

        stream.selection.toggle(100);
        let h_sel = stream.layout_geometry_hash();
        assert_ne!(h_sel, h_stub);

        stream.selection.selected_only = true;
        let h_sel_only = stream.layout_geometry_hash();
        assert_ne!(h_sel_only, h_sel);

        // Clearing everything returns to 0
        stream.expanded_media.clear();
        stream.zoomed_media.clear();
        stream.expanded_bodies.clear();
        stream.revealed_sensitive_media.clear();
        stream.expanded_filter_stubs.clear();
        stream.selection.clear();
        assert_eq!(stream.layout_geometry_hash(), 0);
    }

    #[test]
    fn test_nest_root_and_expand_full_subtree_bfs_dedup_and_cap() {
        // Diamond DAG: 1 -> {2, 3}, 2 -> {4}, 3 -> {4, 5}, 4 -> {6}
        let mut vs = VirtualStream::<NestedPath>::new();
        let keys = vec![1u64];
        let adapter = InlineNestedPathAdapter::with_lazy_targets(|_, path| match path.last() {
            Some(&1) => vec![2, 3],
            Some(&2) => vec![4],
            Some(&3) => vec![4, 5],
            Some(&4) => vec![6],
            _ => Vec::new(),
        });

        // `L` (NestExpandSubtree) expands BFS with per-pass ID dedup: 4 appears only once (under 2)
        let res = vs.execute_inline_nested_command(
            NestedStreamCommand::NestExpandSubtree,
            &keys,
            &adapter,
            80.0,
        );
        assert!(res.handled);
        assert!(res.changed);
        assert!(res.expanded_children);
        let dfs = vs.reply_tree.dfs_paths(1);
        assert_eq!(
            dfs,
            vec![
                vec![1, 2],
                vec![1, 2, 4],
                vec![1, 2, 4, 6],
                vec![1, 3],
                vec![1, 3, 5],
            ]
        );

        // Focus deep node [1, 2, 4, 6], then press `H` (NestRoot) -> returns straight to root (None)
        vs.sub_focus = Some(vec![1, 2, 4, 6]);
        let root_res = vs.execute_inline_nested_command(
            NestedStreamCommand::NestRoot,
            &keys,
            &adapter,
            80.0,
        );
        assert!(root_res.handled);
        assert!(root_res.changed);
        assert_eq!(vs.sub_focus, None);

        // Pressing `H` again at root is a safe no-op
        let noop_res = vs.execute_inline_nested_command(
            NestedStreamCommand::NestRoot,
            &keys,
            &adapter,
            80.0,
        );
        assert!(!noop_res.changed);

        // Node cap test: fan-out of 500 children capped at 10
        let mut capped_tree = InlineReplyTree::new();
        let added = capped_tree.expand_full_subtree(1, None, 10, true, |path| {
            if path == [1] {
                (2..=501).collect()
            } else {
                Vec::new()
            }
        });
        assert_eq!(added, 10);
        assert_eq!(capped_tree.len(), 10);
    }

    #[test]
    fn ctrl_d_on_long_stream_never_jumps_plan_to_tail_spacer_on_default_or_stale_content_height() {
        let mut vs: VirtualStream<u8> = VirtualStream::new();
        let keys: Vec<u64> = (0..150).collect();
        let est_heights = vec![160.0_f32; 150]; // ~24,000px total

        // Case 1: Fresh VirtualStream (default content_height) after a single Ctrl+D (PageDown)
        let res = vs.execute_command(StreamCommand::PageDown, &keys, 80.0);
        assert!(res.handled);
        assert!(vs.scroll_y > 0.0);
        let plan = vs.plan(&est_heights, Some(vs.focused_idx));
        assert!(
            plan.middle_spacer_px == 0.0 && plan.second_range.is_none(),
            "Ctrl+D on a 150-item stream must NOT jump plan to tail leaving a blank middle spacer! got: {plan:?}"
        );

        // Case 2: Stale loading content_height (e.g. 200px while loading before 150 items mounted)
        vs.content_height = 200.0;
        let plan_stale = vs.plan(&est_heights, Some(vs.focused_idx));
        assert!(
            plan_stale.middle_spacer_px == 0.0 && plan_stale.second_range.is_none(),
            "Stale loading content_height must NOT jump plan to tail leaving a blank middle spacer! got: {plan_stale:?}"
        );
    }

    #[test]
    fn visible_stream_hint_range_covers_focused_and_tall_scrolled_posts() {
        // Case 1: Tall 30-post thread (400px/post = 12,000px total), scrolled to post #20 (scroll_y = 8000).
        // A naive scroll_y / 140.0 estimate would overshoot 30 and return an empty range.
        let mut vs: VirtualStream<()> = VirtualStream::new();
        vs.viewport_height = 800.0;
        vs.content_height = 12_000.0;
        vs.scroll_y = 8_000.0;
        vs.focused_idx = 20;
        let r = visible_stream_hint_range(&vs, 30, 800.0, 140.0);
        assert!(r.contains(&20), "focused post #20 must be covered: {r:?}");
        assert!(r.start <= 18 && r.end > 20, "surrounding context expected: {r:?}");

        // Case 2: Unmeasured content_height (0.0) with large scroll_y after jump.
        let mut vs_unmeasured: VirtualStream<()> = VirtualStream::new();
        vs_unmeasured.scroll_y = 2_400.0;
        vs_unmeasured.focused_idx = 2;
        let r2 = visible_stream_hint_range(&vs_unmeasured, 5, 800.0, 140.0);
        assert!(r2.contains(&2), "unmeasured stream must cover focused post: {r2:?}");
        assert!(!r2.is_empty());

        // Case 3: Stale scroll_y == 0 immediately after jumping to post #25.
        let mut vs_jump: VirtualStream<()> = VirtualStream::new();
        vs_jump.viewport_height = 800.0;
        vs_jump.content_height = 15_000.0;
        vs_jump.scroll_y = 0.0;
        vs_jump.focused_idx = 25;
        let r3 = visible_stream_hint_range(&vs_jump, 50, 800.0, 140.0);
        assert!(r3.contains(&25), "jump target #25 must be covered even if scroll_y lags: {r3:?}");
    }

    #[test]
    fn spoiler_reveal_per_item_and_tab_wide_toggle_and_hash_invalidation() {
        let mut vs: VirtualStream<()> = VirtualStream::new();
        assert!(!vs.is_spoiler_revealed(10));
        assert_eq!(vs.expansion_state_hash(), 0);

        // Per-item toggle on
        assert!(vs.toggle_spoiler_revealed(10));
        assert!(vs.is_spoiler_revealed(10));
        assert!(!vs.is_spoiler_revealed(20));
        let h1 = vs.expansion_state_hash();
        assert_ne!(h1, 0);

        // Tab-wide reveal on clears per-item overrides and reveals everything
        assert!(vs.toggle_all_spoilers());
        assert!(vs.is_spoiler_revealed(10));
        assert!(vs.is_spoiler_revealed(20));
        let h2 = vs.expansion_state_hash();
        assert_ne!(h2, h1);

        // Per-item toggle while tab-wide is active re-hides just that item
        assert!(!vs.toggle_spoiler_revealed(10));
        assert!(!vs.is_spoiler_revealed(10));
        assert!(vs.is_spoiler_revealed(20));

        // Tab-wide reveal off resets all to concealed and hash returns to 0
        assert!(!vs.toggle_all_spoilers());
        assert!(!vs.is_spoiler_revealed(10));
        assert!(!vs.is_spoiler_revealed(20));
        assert_eq!(vs.expansion_state_hash(), 0);
    }
}
